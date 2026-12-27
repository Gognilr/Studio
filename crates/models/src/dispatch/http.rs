use super::Prepared;
use serde::Deserialize;
use std::time::Duration;
const MAX: usize = 384 * 1024;
#[derive(Deserialize)]
struct Message {
    content: String,
}
#[derive(Deserialize)]
struct Choice {
    message: Message,
    finish_reason: String,
}
#[derive(Deserialize)]
pub struct Usage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
}
#[derive(Deserialize)]
struct Wire {
    choices: Vec<Choice>,
    usage: Option<Usage>,
}
pub struct Reply {
    pub content: Result<String, &'static str>,
    pub usage: Option<Usage>,
}
pub async fn until_cancel<F, T>(
    cancel: &mut tokio::sync::oneshot::Receiver<()>,
    operation: F,
) -> Result<T, &'static str>
where
    F: std::future::Future<Output = Result<T, &'static str>>,
{
    tokio::select! {biased; _=cancel=>Err("已中止本机网络任务，已送达服务商的内容不能撤回，费用未知。"),r=operation=>r}
}
fn bounded_http_client() -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(60))
}
pub async fn send(p: &Prepared, secret: &str) -> Result<Reply, &'static str> {
    let client = bounded_http_client()
        .https_only(true)
        .build()
        .map_err(|_| "无法初始化 HTTPS 客户端。")?;
    exchange(&client, &p.endpoint, &p.body, secret).await
}
async fn exchange(
    client: &reqwest::Client,
    url: &str,
    body: &serde_json::Value,
    secret: &str,
) -> Result<Reply, &'static str> {
    let mut res = client
        .post(url)
        .bearer_auth(secret)
        .json(body)
        .send()
        .await
        .map_err(|_| "连接失败或超时，费用未知，不会自动重试。")?;
    if !res.status().is_success() {
        return Err(match res.status().as_u16() {
            401 | 403 => "服务拒绝凭据，请检查 Key。",
            404 => "未找到服务或模型。",
            429 => "服务限流，未自动重试。",
            300..=399 => "服务要求重定向，已停止。",
            _ => "服务请求失败，未自动重试。",
        });
    }
    if res.content_length().unwrap_or(0) > MAX as u64 {
        return Err("服务响应过大。");
    }
    let mut buf = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| "服务响应中断。")? {
        if chunk.len() > MAX - buf.len() {
            return Err("服务响应过大。");
        }
        buf.extend_from_slice(&chunk)
    }
    let mut wire: Wire = serde_json::from_slice(&buf).map_err(|_| "服务响应不符合接口约定。")?;
    let content = if wire.choices.len() != 1 {
        Err("返回选项数量异常。")
    } else {
        let choice = wire.choices.remove(0);
        if choice.finish_reason != "stop" {
            Err("模型回答未完整结束。")
        } else {
            Ok(choice.message.content)
        }
    };
    Ok(Reply {
        content,
        usage: wire.usage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };

    #[tokio::test]
    async fn s11_single_window_has_a_real_sixty_second_network_deadline() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(75)))
                .unwrap();
            let mut body = [0u8; 4096];
            assert!(socket.read(&mut body).unwrap() > 0);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8000\r\n\r\n{")
                .unwrap();
            while let Ok(n) = socket.read(&mut body) {
                if n == 0 {
                    break;
                }
            }
        });
        // Production uses the identical deadlines, but additionally requires HTTPS.
        let client = bounded_http_client().no_proxy().build().unwrap();
        let start = std::time::Instant::now();
        let r = exchange(
            &client,
            &format!("http://{address}"),
            &json!({}),
            "fictional",
        )
        .await;
        assert!(r.is_err());
        let duration = start.elapsed();
        assert!(
            duration >= Duration::from_secs(55) && duration < Duration::from_secs(75),
            "{duration:?}"
        );
        eprintln!("S11 actual request elapsed {duration:?}");
        drop(client);
        tokio::task::spawn_blocking(move || server.join().unwrap())
            .await
            .unwrap();
    }
    #[tokio::test]
    async fn cancellation_drops_a_real_stalled_loopback_response() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let (seen, received) = tokio::sync::oneshot::channel();
        let server = thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            let mut req = [0; 8192];
            assert!(c.read(&mut req).unwrap() > 0);
            write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Length: 9000\r\nConnection: close\r\n\r\n{{"
            )
            .unwrap();
            let _ = seen.send(());
            c.set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            loop {
                match c.read(&mut req) {
                    Ok(0) => break,
                    Ok(_) => (),
                    Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => break,
                    Err(e) => panic!("HTTP request was not closed: {e}"),
                }
            }
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let (stop, mut cancel) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            received.await.unwrap();
            stop.send(()).unwrap();
        });
        let result = until_cancel(
            &mut cancel,
            exchange(&client, &format!("http://{addr}"), &json!({}), "fixture"),
        )
        .await;
        assert!(matches!(result,Err(e) if e.contains("中止")));
        drop(client);
        tokio::task::spawn_blocking(move || server.join().unwrap())
            .await
            .unwrap();
    }
    #[tokio::test]
    async fn optional_fixed_probe_sends_only_the_constant_and_checks_the_marker() {
        use crate::dispatch::probe::{verify, Probe, TEXT};
        let lock = super::super::tests::fixture();
        let p = Probe {
            project: lock.project,
            revision: 1,
            seq: 1,
            source_sha: lock.scope.source_sha256,
            provider: lock.scope.provider,
            base_url: lock.scope.base_url,
            model: "fake".into(),
            budget_usd_cents: 200,
            max_calls: 2,
            price: lock.price,
        }
        .prepare("e2f4f852-7e5b-4dbb-9f8a-56b17aca7d1e")
        .unwrap();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            use std::io::{BufRead, BufReader};
            let (mut c, _) = listener.accept().unwrap();
            let mut r = BufReader::new(&c);
            let mut len = None;
            loop {
                let mut l = String::new();
                assert!(r.read_line(&mut l).unwrap() > 0);
                if l == "\r\n" {
                    break;
                }
                if let Some(n) = l.to_ascii_lowercase().strip_prefix("content-length:") {
                    len = Some(n.trim().parse::<usize>().unwrap());
                }
            }
            let mut body = vec![0; len.unwrap()];
            r.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
                json!({"model":"fake","max_tokens":16,"stream":false,"messages":[{"role":"user","content":TEXT}]})
            );
            let out=json!({"choices":[{"message":{"content":"STUDIO_OK"},"finish_reason":"stop"}],"usage":{"prompt_tokens":12,"completion_tokens":4}}).to_string();
            write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                out.len(),
                out
            )
            .unwrap();
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .build()
            .unwrap();
        let res = exchange(
            &client,
            &format!("http://{addr}/v1/chat/completions"),
            &p.body,
            "fictional",
        )
        .await
        .unwrap();
        server.join().unwrap();
        verify(&res.content.unwrap()).unwrap();
        assert_eq!(res.usage.unwrap().completion_tokens, 4);
    }
    // Wire-level test, an isolated loopback fixture. Public send() remains HTTPS-only.
    #[tokio::test]
    async fn locally_delivers_one_chat_request_and_normalizes_reply() {
        for provider in ["deepseek", "qwen", "openai_compatible"] {
            let mut f = super::super::tests::fixture();
            f.scope.provider = provider.into();
            f.confirmed_scope_sha = f.scope.compute_scope_sha().unwrap();
            let prepared = f.build().unwrap();
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let dst = listener.local_addr().unwrap();
            let t = thread::spawn(move || {
                let (mut c, _) = listener.accept().unwrap();
                let mut buf = Vec::new();
                let mut tmp = [0u8; 4096];
                loop {
                    let n = c.read(&mut tmp).unwrap();
                    assert!(n > 0);
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(i) = buf.windows(4).position(|x| x == b"\r\n\r\n") {
                        let h = String::from_utf8_lossy(&buf[..i]).to_ascii_lowercase();
                        assert!(h.starts_with("post /test/chat/completions "));
                        assert!(h.contains("authorization: bearer fixture-only"));
                        let len = h
                            .lines()
                            .find_map(|x| x.strip_prefix("content-length: "))
                            .unwrap()
                            .trim()
                            .parse::<usize>()
                            .unwrap();
                        if buf.len() >= i + 4 + len {
                            let j: serde_json::Value =
                                serde_json::from_slice(&buf[i + 4..]).unwrap();
                            assert_eq!(j["stream"], false);
                            break;
                        }
                    }
                }
                let proposal = json!({"pages":[{"page":1,"source":"notes","quote":"切勿急冷","outline":"约束","narration":"切勿急冷。","visual_note":""}]});
                let body=json!({"choices":[{"message":{"content":proposal.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":320,"completion_tokens":50}}).to_string();
                write!(c,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
            });
            let client = reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .unwrap();
            let reply = exchange(
                &client,
                &format!("http://{dst}/test/chat/completions"),
                &prepared.body,
                "fixture-only",
            )
            .await
            .unwrap();
            t.join().unwrap();
            assert_eq!(
                prepared.suggestions(&reply.content.unwrap()).unwrap()[0].quote,
                "切勿急冷"
            );
            assert_eq!(reply.usage.unwrap().prompt_tokens, 320);
        }
    }
}
