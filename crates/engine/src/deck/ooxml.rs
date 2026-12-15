//! Presentation order comes from sldIdLst only. Never infer a relationship from
//! a ZIP filename: reordering/deleting slides does not renumber the parts.
use super::{DeckError, ParsedSlide};
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{Namespace, ResolveResult};
use quick_xml::{NsReader, XmlVersion};
use std::collections::{HashMap, HashSet};
use DeckError::{InvalidRelationship as BadRel, InvalidXml as BadXml};

const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const STRICT_REL: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";
const MAIN: &str = "ppt/presentation.xml";
const MAIN_RELS: &str = "ppt/_rels/presentation.xml.rels";
type Entries = HashMap<String, Vec<u8>>;
type Slides = (Vec<ParsedSlide>, Option<[u32; 2]>);

fn xml(bytes: &[u8]) -> Result<&str, DeckError> {
    std::str::from_utf8(bytes)
        .map(|s| s.trim_start_matches('\u{feff}'))
        .map_err(|_| BadXml)
}

fn walk(
    input: &str,
    root: &str,
    mut visit: impl FnMut(&NsReader<&[u8]>, Event<'_>, usize) -> Result<(), DeckError>,
) -> Result<(), DeckError> {
    let mut reader = NsReader::from_str(input);
    reader.config_mut().expand_empty_elements = true;
    let mut depth = 0;
    let mut seen = false;
    loop {
        let event = reader.read_event().map_err(|_| BadXml)?;
        match &event {
            Event::Start(e) => {
                if depth == 0 {
                    if seen || e.local_name().as_ref() != root {
                        return Err(BadXml);
                    }
                    seen = true;
                }
                depth += 1;
                if depth > 256 {
                    return Err(BadXml);
                }
            }
            Event::DocType(_) | Event::Empty(_) => return Err(BadXml),
            Event::Eof if seen && depth == 0 => return Ok(()),
            Event::Eof => return Err(BadXml),
            _ => {}
        }
        let end = matches!(event, Event::End(_));
        visit(&reader, event, depth)?;
        if end {
            depth = depth.checked_sub(1).ok_or(BadXml)?;
        }
    }
}

fn attr(e: &BytesStart<'_>, name: &str) -> Result<Option<String>, DeckError> {
    e.try_get_attribute(name)
        .map_err(|_| BadXml)?
        .map(|a| {
            a.normalized_value(XmlVersion::Implicit1_0)
                .map(|s| s.into_owned())
                .map_err(|_| BadXml)
        })
        .transpose()
}

fn number(e: &BytesStart<'_>, name: &str) -> Result<u32, DeckError> {
    attr(e, name)?
        .and_then(|s| s.parse().ok())
        .filter(|n| *n != 0)
        .ok_or(BadRel)
}

fn rel_id(reader: &NsReader<&[u8]>, e: &BytesStart<'_>) -> Result<String, DeckError> {
    let mut id = None;
    for item in e.attributes() {
        let a = item.map_err(|_| BadXml)?;
        let (ns, name) = reader.resolver().resolve_attribute(a.key);
        if name.as_ref() == "id" && matches!(ns, ResolveResult::Bound(Namespace(REL | STRICT_REL)))
        {
            if id.is_some() {
                return Err(BadRel);
            }
            id = Some(
                a.normalized_value(XmlVersion::Implicit1_0)
                    .map_err(|_| BadXml)?
                    .into_owned(),
            );
        }
    }
    id.filter(|s| !s.is_empty()).ok_or(BadRel)
}

#[derive(Default)]
struct Relationships {
    slides: HashMap<String, String>,
    notes: Option<String>,
    chart: bool,
}

fn relationships(text: &str) -> Result<Relationships, DeckError> {
    let mut out = Relationships::default();
    let mut ids = HashSet::new();
    walk(text, "Relationships", |_, event, depth| {
        let Event::Start(e) = event else {
            return Ok(());
        };
        if depth != 2 || e.local_name().as_ref() != "Relationship" {
            return Ok(());
        }
        let id = attr(&e, "Id")?.filter(|s| !s.is_empty()).ok_or(BadRel)?;
        let target = attr(&e, "Target")?
            .filter(|s| !s.is_empty())
            .ok_or(BadRel)?;
        let kind = attr(&e, "Type")?.ok_or(BadRel)?;
        if !ids.insert(id.clone()) {
            return Err(BadRel);
        }
        if attr(&e, "TargetMode")?.is_some_and(|mode| mode != "Internal")
            || target.contains([':', '\\'])
            || target.starts_with("//")
        {
            return Err(DeckError::ExternalMediaRejected);
        }
        let (ns, local) = kind.rsplit_once('/').ok_or(BadRel)?;
        if local.eq_ignore_ascii_case("vbaProject") {
            return Err(DeckError::MacroRejected);
        }
        if matches!(ns, REL | STRICT_REL) {
            match local {
                "slide" => {
                    out.slides.insert(id, target);
                }
                "notesSlide" if out.notes.is_some() => return Err(BadRel),
                "notesSlide" => out.notes = Some(target),
                "chart" => out.chart = true,
                _ => {}
            }
        }
        Ok(())
    })?;
    Ok(out)
}

// OPC targets are relative to the owning XML part, NOT to its _rels directory.
// Resolve within the ZIP namespace only, never against the host filesystem.
fn part(owner: &str, target: &str) -> Result<String, DeckError> {
    let mut segments = if target.starts_with('/') {
        vec![]
    } else {
        owner.rsplit_once('/').ok_or(BadRel)?.0.split('/').collect()
    };
    for segment in target.trim_start_matches('/').split('/') {
        match segment {
            "." => {}
            ".." => {
                segments.pop().ok_or(BadRel)?;
            }
            "" => return Err(BadRel),
            s if s.contains(['?', '#', '%']) => return Err(BadRel),
            s => segments.push(s),
        }
    }
    let path = segments.join("/");
    if !path.starts_with("ppt/") || !path.ends_with(".xml") {
        return Err(BadRel);
    }
    Ok(path)
}

#[derive(Default)]
struct Content {
    paragraphs: Vec<String>,
    chart: bool,
    timing: bool,
}

fn content(text: &str, notes: bool) -> Result<Content, DeckError> {
    let mut result = Content::default();
    let mut body = !notes;
    let mut drawing_text = false;
    let mut paragraph = String::new();
    walk(text, if notes { "notes" } else { "sld" }, |_, event, _| {
        match event {
            Event::Start(e) => match e.local_name().as_ref() {
                "sp" if notes => body = false,
                "ph" if notes => body = attr(&e, "type")?.as_deref() == Some("body"),
                "p" => paragraph.clear(),
                "br" if body => paragraph.push('\n'),
                "t" => drawing_text = body,
                "chart" => result.chart = true,
                "timing" => result.timing = true,
                _ => {}
            },
            Event::End(e) => match e.local_name().as_ref() {
                "sp" if notes => body = false,
                "t" => drawing_text = false,
                "p" if body && !paragraph.trim().is_empty() => {
                    result.paragraphs.push(paragraph.trim().to_owned());
                    paragraph.clear();
                }
                _ => {}
            },
            Event::Text(s) if drawing_text => paragraph.push_str(&s),
            Event::CData(s) if drawing_text => paragraph.push_str(&s),
            Event::GeneralRef(s) if drawing_text => {
                if let Some(c) = s.resolve_char_ref().map_err(|_| BadXml)? {
                    paragraph.push(c);
                } else {
                    paragraph
                        .push_str(quick_xml::escape::resolve_predefined_entity(&s).ok_or(BadXml)?);
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    Ok(result)
}

pub(super) fn parse(entries: &Entries) -> Result<Slides, DeckError> {
    let mut rels = HashMap::new();
    for (name, data) in entries {
        if name.to_ascii_lowercase().ends_with(".rels") {
            rels.insert(name.as_str(), relationships(xml(data)?)?);
        } else if name.eq_ignore_ascii_case("[Content_Types].xml") {
            let types = xml(data)?.to_ascii_lowercase();
            if types.contains("macroenabled") || types.contains("vbaproject") {
                return Err(DeckError::MacroRejected);
            }
        }
    }
    let get = |path: &str| xml(entries.get(path).ok_or(BadRel)?);
    let main_rels = rels.get(MAIN_RELS).ok_or(BadRel)?;
    let mut parts = Vec::new();
    let mut ids = HashSet::new();
    let mut paths = HashSet::new();
    let mut in_list = false;
    let mut seen_list = false;
    let mut size = None;
    walk(get(MAIN)?, "presentation", |reader, event, depth| {
        match event {
            Event::Start(e) if depth == 2 && e.local_name().as_ref() == "sldIdLst" => {
                if seen_list {
                    return Err(BadRel);
                }
                seen_list = true;
                in_list = true;
            }
            Event::Start(e) if depth == 2 && e.local_name().as_ref() == "sldSz" => {
                size = Some([number(&e, "cx")?, number(&e, "cy")?]);
            }
            Event::Start(e) if in_list && depth == 3 && e.local_name().as_ref() == "sldId" => {
                let id = number(&e, "id")?;
                let key = rel_id(reader, &e)?;
                let path = part(MAIN, main_rels.slides.get(&key).ok_or(BadRel)?)?;
                if !ids.insert(id) || !paths.insert(path.clone()) {
                    return Err(BadRel);
                }
                parts.push((id, path));
            }
            Event::End(_) if depth == 2 => in_list = false,
            _ => {}
        }
        Ok(())
    })?;
    if parts.is_empty() {
        return Err(DeckError::NoSlidesFound);
    }
    let mut slides = Vec::with_capacity(parts.len());
    for (slide_id, slide_path) in parts {
        let page = slides.len() as u32 + 1;
        let data = content(get(&slide_path)?, false)?;
        let (dir, name) = slide_path.rsplit_once('/').ok_or(BadRel)?;
        let rel_path = format!("{dir}/_rels/{name}.rels");
        let slide_rels = rels.get(rel_path.as_str());
        let source_notes = match slide_rels.and_then(|r| r.notes.as_ref()) {
            Some(target) => content(get(&part(&slide_path, target)?)?, true)?
                .paragraphs
                .join("\n"),
            None => String::new(),
        };
        let title = data
            .paragraphs
            .first()
            .cloned()
            .unwrap_or_else(|| format!("第 {page} 页"));
        let body_text = if data.paragraphs.len() > 1 {
            data.paragraphs[1..].join("\n")
        } else {
            data.paragraphs.first().cloned().unwrap_or_default()
        };
        slides.push(ParsedSlide {
            page,
            slide_id,
            title,
            body_text,
            source_notes,
            has_chart: data.chart || slide_rels.is_some_and(|r| r.chart),
            has_staticized_animation: data.timing,
            missing_image: true,
            image_data_url: None,
        });
    }
    Ok((slides, size))
}
