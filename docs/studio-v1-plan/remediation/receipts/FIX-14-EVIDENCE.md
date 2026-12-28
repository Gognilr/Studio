# FIX-14 命令与原始退出码

均从 .local/fix14/<标识>.log、对应 .exit 读回，调用参数逐条记录在 .cmd.json（未用用户凭据或私人材料）。生成后复读的本轮完整 index.json 指纹：7123dafd963132bf03d50912615cdebbffff8e9f6828bc6bfdef61668a293c95。命令中的临时工作目录均在受控演练区或系统分配的隔离临时区，未写入日用仓。两套 Vitest 分组与总G1有重合，不相加。

|标识 / 覆盖|实际命令（隔离仓根的相对名）|退出|原始日志 SHA-256|
|---|---|---:|---|
|browser：C生产网页正常首页→独配，非原生，不绕过第五步|python -B -X utf8 .local/fix14/browser.py|0|e3e4878bacfcfd25d1bbfc97111d798bd7fe79ecd14674b3279f8cc81dc1aad2|
|content-ui：9套106项，受控教材/独配文本/账单；0跳过|pnpm.cmd --filter @studio/desktop exec vitest run --reporter verbose src/__tests__/audio-pipeline.test.ts src/__tests__/voiceDraftFlow.test.ts src/__tests__/voiceDraft.test.ts src/__tests__/teaching-plan.test.ts src/__tests__/offline-authoring.test.ts src/__tests__/courseText.test.ts src/__tests__/property-drawer.test.ts src/__tests__/model-dispatch.test.ts src/__tests__/model-windows.test.ts|0|0d14d074d27c20a150feb48e63701bb86a56d72bf398de3b05bcc15a86588afd|
|crosscheck：F1两份实物、驱动固定值、原日志与63位转抄对比；逐卡原红与修后、所有合同编号检查|python -B -X utf8 .local/fix14/crosscheck.py|0|6b7008a89ba8df0c9f834ff3fa87b3af70b87f83e8a448353319bbf571c16d9c|
|delivery：历史写错、文件搬移、关闭重开、准确补记、不重写及不恢复批准：原生1项|cargo test --locked --offline -j1 -p studio-desktop --lib fix11_reopen_verified_files_registers_once_without_rewriting_or_restoring_approval -- --nocapture|0|ed23cd928fbd6320893ad081aa7ff774463bf5212ea20cfc6538b92fa727f9f2|
|diag-bind：诊断不能随读法更改转用：原生1项|cargo test --locked --offline -j1 -p studio-desktop --lib diagnostic_cannot_follow_moved_or_changed_reading -- --nocapture|0|54d2345de9eee86b2803da1569358c031271fe4251d2a22a691d0c02c34f6750|
|front：8套90项，前端受控IPC，含恢复/任务/用途/交付错回执；0跳过|pnpm.cmd --filter @studio/desktop exec vitest run --reporter verbose src/__tests__/resume.test.ts src/__tests__/native-sample.test.ts src/__tests__/production-receipts.test.ts src/__tests__/review-scene-frames.test.ts src/__tests__/workspace-purpose.test.ts src/__tests__/job-ownership.test.ts src/__tests__/s08-queue.test.ts src/__tests__/audit-regressions.test.ts|0|145da7c61dc06aba69142db563b24c396eaf6166d79dda8387422b337b8b8fcd|
|identity：普通Release物理EXE/描述符及已有B布局逐件确证|pwsh -NoProfile -File scripts/private-candidate.ps1 -Descriptor .local\fix13-C\release\private-candidate.json -ExpectedSha 5ad900806eb5071031e495172f3d1fb2db83130cc02c2a20935487d3e73189f0 -Exe .local\fix13-C\release\studio-desktop.exe -RuntimeRoot .local\fix13-B\layout|0|afd83cccff2a244be703c293307ddf46f613511a878576cd6a92c20a37d99763|
|materials：第一次按FIX13表内F1 SHA核对，在输入散列处失败；未把失败当通过|python -B -X utf8 .local/fix14/materials.py|1|17205e167f733383ee6ad7ddee8ee1804184deacaddbecf46d8aba814831bd35|
|materials-corrected：修正见证字符串，重跑相同实物比较；A/B/C原始门禁59条、源、PE、语音诊断件|python -B -X utf8 .local/fix14/materials-corrected.py|0|9a3d7b6f5080d4cf74f306408e0ac43c6deb8dea84b08f3f94dd4a0617e1a876|
|reorder：重排坏手补图、损坏创建新版本拒绝/正确读回：2项|cargo test --locked --offline -j1 -p studio-desktop --lib reordered_deck_manual_png -- --nocapture|0|a09a9d205b5998d6f6d302bbb34c535638148b7c8913cc973c72e8eada25de61|
|semantic：受信Python，生产比较27例（17基线+10错义）及独立回执复核；不合成|.local\fix13-B\layout\engines\TrainingVoiceOffline\runtime\python\python.exe -I -B -X utf8 scripts/tests/s02-asr.py|0|aa05f80926cf1696b0f3b9e67264c24202f674830d0efcb9d150715c0e00828c|
|snapshot-capture：上卡虚构库以新副本封存，产生可校验摘要|python -B -X utf8 scripts/upgrade_snapshot.py capture .local\fix14\fictional-source .local\fix14\sealed|0|8e9bf1e6b016a0c633a18bd73b19e089bb0b5ab00cca13301ba209d20904a033|
|snapshot-decode：恢复副本章节完整解码至null，不生成新成片|.local\fix13-B\layout\engines\TrainingVoiceOffline\runtime\ffmpeg\bin\ffmpeg.exe -nostdin -v error -xerror -i .local\fix14\restored\productions\demo\render-v0001\render-1\chapter-1.mp4 -f null -|0|e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855|
|snapshot-inspect：本轮源副本已隔离，快照单独核对并展开|python -B -X utf8 scripts/upgrade_snapshot.py inspect .local\fix14\sealed .local\fix14\restored 056baa35fc31678636a255d3782c747f2107204da2e75ac37034e7a0fb9db462|0|76251199c9a0cde1aa1c9e71a382a4e5eb18a065f4e28c1c87f399a758adfe96|
|snapshot-native：实际检查点、稿与图绑定，4件包，仍无批准；正式ignored定向命中1项|cargo test --locked --offline -j1 -p studio-desktop --lib independent_f1b_inspection -- --ignored --nocapture|0|98abee1ad4d8507e33217cdae86379319e9aceabb5ecdf4120936e36ccfe64ba|
|snapshot-unit：隔离脚本快照15/15（含低盘/中断模拟）|python -B -X utf8 -m unittest discover -v -s scripts/tests -p test_upgrade_snapshot.py|0|3eca48b6fd8310c198efaca298906e5edb953adfae678122e8bfab9369f30db0|
|source：正式源码身份（不包含私声与文档）|python -I -B scripts/candidate_identity.py source|0|f79815140e96586d1254c99a8fe675c53f0dfb891c2628590ab48f4a14fbf73f|
|speech-review：播放覆盖、数字、唯一同音边界、历史记录否决：4项|cargo test --locked --offline -j1 -p studio-engine --lib voice_review::tests -- --nocapture|0|5ce04ee1bf41067d7e14d9108e954bd7df99866e24c0d1be008a008277322916|
|withdraw：普通用途撤回/到期/重开/持久化写错：原生1项|cargo test --locked --offline -j1 -p studio-desktop --lib s05_os_sealed_playback_expiry_withdrawal_and_write_failure -- --nocapture|0|a517c64e4e54ee4d67e2a375ae6773220fb0789febc3c56cd06cafa4602983a8|

## 原G1的15处忽略（不算172个通过）

以下逐字取用例名；本审明确选择其中的快照恢复用例重演，没有为了补绿全量执行 ignored。
- project::snapshot_inspection_test::independent_f1b_inspection
- render_inputs::tests::manual_mark_short_scene_runs_real_motion_adapter
- review_delivery::s09_windows::s12_frame_lease_reads_one_bundle_not_310_and_invalidates_changes
- voice::preview_worker::formal::windows_negative::actual_actor_cancels_its_child_tree_and_rejects_bad_frames
- voice::tests::s12_ten_thousand_entries_index_reads_verified_wav_and_rebuilds
- offline_f1_two_paragraphs_with_synthetic_vowels
- offline_f1_two_paragraphs_with_windows_system_reference
- scoped_preview_then_revoked_cache_is_rejected_before_runtime
- real_three_segment_stage_no_export
- real_media_must_match_a_separate_review_before_export
- motion::tests::source_timed_mark_and_board_change_actual_frames
- native_render::tests::forked_revision_reuses_only_unchanged_scene_and_keeps_previous_export
- native_render::tests::s07_named_chapters_survive_mux_and_have_local_and_full_subtitles
- native_render::tests::two_chapters_real_media_cache_and_cancel
- quiz_card::tests::real_chinese_question_and_answer_card

## 独立原件图与边界

- C-home.png：e5d3b1bf3caac4352930e8d03252a8d29a647a6666eaf57a4e82af6863549b3c
- C-audio.png：de8c754ceb024cd56ba8e54aa9d3283fe8337fc364d8d118b8c62d63aa4fbf7e
- recovery-witness.json：ffae3c0cac454b2bfc9ee9e1e0c20613fca93cfc08da07c56f151ee8356b3792
