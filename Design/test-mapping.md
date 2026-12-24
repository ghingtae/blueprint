# Python 테스트와 Rust 테스트의 대응표

> 지우기 전의 기록이다. 여기 적힌 Python 테스트와 `Parity/diff_cli.py` 는 2026-12-24 에 지웠다. 태그 `src-v0.3.0` 에 있다.

작성일 2026-12-21. `Design/bcode-rust.md` 11절 1단계의 완료 조건("`tests/test_hooks.py` 와 `tests/test_new_service.py` 의 시나리오마다 대응하는 Rust 테스트가 있고 통과한다")을 확인하는 표다.

Rust 테스트는 실행 파일을 띄워 종료 코드와 출력을 본다. 훅은 `crates/app/tests/hooks.rs`(`merge-gate` 는 `merge_gate.rs`, 새 버전 알림은 `update.rs`), `new-service` 는 `crates/app/tests/new_service.rs` 에 있다. 아래 표의 Rust 이름은 그 파일 안의 함수 이름이다. `links::` 로 시작하는 것은 심볼릭 링크를 만드는 테스트라 `cfg(unix)` 이고 Windows 에서는 돌지 않는다.

세 번째 열은 `Parity/diff_cli.py` 가 같은 시나리오로 두 판의 출력을 직접 비교하는 이름이다. 비어 있으면 그 시나리오는 Rust 테스트만 있다.

확인한 것(macOS, 2026-12-21, 3·4차 리뷰를 처리한 뒤). `cargo test --workspace --locked` 가 212개를 돌려 전부 통과한다. `python3 -m unittest discover -s tests` 가 77개를 돌려 전부 통과한다. `python3 Parity/diff_cli.py --min-scenarios 240` 이 246개 시나리오에서 예외 밖의 차이 0건, 쓰이지 않은 예외 0건으로 끝난다(종료 코드 0). 그 가운데 5개 시나리오는 미승인 예외로만 설명되고, `python3 Parity/diff_cli.py --unapproved` 는 미승인 예외 6건을 세고 1 로 끝난다. 사용자가 승인하기 전까지 그것이 정상이다. `python3 Parity/fuzz_guard.py` 는 무작위 Bash 명령 6000개에서 Python 판이 막고 Rust 판이 놓친 것 0건으로 끝난다. Linux 와 Windows 에서는 CI 가 돌린다. 이 문서를 쓰는 시점에는 그 결과를 보지 못했다.

확인한 것(macOS, 2026-12-22, TypeScript 를 node 와 `typescript` 패키지로 읽게 바꾼 뒤). `cargo test --workspace --locked` 가 217개를 돌려 전부 통과한다. `python3 -m unittest discover -s tests` 가 89개를 돌려 전부 통과한다. `python3 Parity/diff_cli.py --min-scenarios 240` 이 281개 시나리오에서 예외 밖의 차이 0건, 쓰이지 않은 예외 0건으로 끝난다. 그 가운데 6개 시나리오는 미승인 예외로만 설명되고 `--unapproved` 는 8건을 센다.

확인한 것(macOS, 20차 리뷰 뒤 `diff_cli.py` 를 바이트 비교로 바꾼 뒤). `cargo test --workspace --locked` 가 233개를 돌려 전부 통과한다. `python3 -m unittest discover -s tests` 가 108개를 돌려 전부 통과한다. `python3 Parity/diff_cli.py --min-scenarios 240` 이 280개 시나리오에서 예외 밖의 차이 0건, 쓰이지 않은 예외 0건으로 끝난다. 그 가운데 11개 시나리오는 미승인 예외로만 설명되고 `--unapproved` 는 11건을 센다. 컴파일러가 죽는 파일은 diff_cli 에서 빠졌고 두 판의 `a_file_that_crashes_the_compiler_fails_the_run_and_the_rest_is_still_judged`(`crates/app/tests/check.rs`, `tests/test_archcheck.py`)가 같은 계약을 본다.

## tests/test_hooks.py

아래 표의 테스트 함수 25개(하위 사례까지 세면 32개)에는 모두 대응하는 Rust 테스트가 있다. `LockedConfigTest` 와 `PromptTest` 의 대응은 표 뒤에 따로 적는다. `AgentNameTest`(스킬이 부르는 에이전트 이름)와 `UnreadableTsReaderTest`(Python 훅이 `ts_reader.js` 를 읽지 못하는 경우. Rust 판은 실행 파일에 넣어 둔다)는 Rust 테스트가 없다.

| Python 테스트 | Rust 테스트 | diff_cli 시나리오 |
|---|---|---|
| `GuardTest.test_blocks_writing_a_secret_file` | `guard_blocks_writing_a_secret_file` | `hook:guard:write-secret-file` |
| `GuardTest.test_blocks_reading_a_signing_key` | `guard_blocks_reading_a_signing_key` | `hook:guard:read-signing-key` |
| `GuardTest.test_blocks_editing_generated_contract_code` | `guard_blocks_editing_generated_contract_code` | `hook:guard:edit-generated` |
| `GuardTest.test_blocks_generated_edit_when_config_is_malformed` | `guard_blocks_a_generated_edit_when_the_config_is_malformed` | `hook:guard:edit-generated-broken-config` |
| `GuardTest.test_allows_reading_generated_contract_code` | `guard_allows_reading_generated_contract_code` | `hook:guard:read-generated` |
| `GuardTest.test_allows_ordinary_source_edit` | `guard_allows_an_ordinary_source_edit` | `hook:guard:edit-ordinary-source` |
| `BashGuardTest.test_blocks_shell_access_to_secrets` (명령 5개) | `guard_blocks_shell_access_to_secrets` (같은 5개) | `hook:guard:bash-cat-env`, `bash-cat-env-example`, `bash-cp-p12`, `bash-grep-quoted-keystore`, `bash-redirect-to-settings` |
| `BashGuardTest.test_allows_ordinary_commands` (명령 4개) | `guard_allows_ordinary_shell_commands` (같은 4개) | `hook:guard:bash-ls`, `bash-pytest`, `bash-git-status`, `bash-cat-env-dot-example` |
| `SymlinkGuardTest.test_a_link_to_a_secret_file_is_blocked` | `links::a_link_to_a_secret_file_is_blocked` | `hook:guard:link-to-secret` |
| `SymlinkGuardTest.test_editing_generated_code_through_a_link_is_blocked` | `links::editing_generated_code_through_a_link_is_blocked` | `hook:guard:link-to-generated` |
| `SymlinkGuardTest.test_editing_through_a_link_checks_the_file_it_points_to` | `links::editing_through_a_link_checks_the_file_it_points_to` | `hook:post-edit:through-a-link` |
| `SymlinkGuardTest.test_a_file_and_a_link_to_it_report_each_violation_once` | `links::a_file_and_a_link_to_it_report_each_violation_once` | `cli:file-and-its-link-once` |
| `SymlinkGuardTest.test_a_broken_config_can_be_fixed_through_its_real_file` | `links::a_broken_config_can_be_fixed_through_its_real_file` | `hook:guard:broken-config-real-file`, `broken-config-other-file` |
| `PostEditTest.test_reports_violation_back_to_claude` | `post_edit_reports_a_violation_back_to_claude` | `hook:post-edit:python-violation` |
| `PostEditTest.test_reports_violation_when_the_path_is_typed_in_other_case` | `post_edit_reports_a_violation_when_the_path_is_typed_in_another_case` | `hook:post-edit:path-in-other-case` |
| `PostEditTest.test_unicode_normalization_of_the_path_does_not_crash` | `post_edit_survives_another_unicode_normalization_of_the_path` | `hook:post-edit:path-in-other-normalization` |
| `PostEditTest.test_reports_typescript_violation_through_the_compiler` | `post_edit_reports_a_typescript_violation_through_the_compiler`. node 가 없을 때는 `post_edit_reports_that_a_typescript_file_went_unchecked_without_node` | `hook:post-edit:typescript-violation`, `hook:post-edit:typescript-without-node` |
| `PostEditTest.test_clean_file_passes_silently` | `post_edit_passes_a_clean_file_silently` | `hook:post-edit:clean-file` |
| `PostEditTest.test_file_outside_any_service_is_ignored` | `post_edit_ignores_a_file_outside_any_service` | `hook:post-edit:outside-any-service` |
| `PostEditTest.test_file_outside_every_root_of_a_service_is_ignored` | `post_edit_ignores_a_file_outside_every_root_of_a_service` | `hook:post-edit:outside-every-root` |
| `PostEditTest.test_adding_an_exception_to_config_is_reported` | `post_edit_reports_an_exception_added_to_the_config` | `hook:post-edit:config-exception` |
| `PostBashTest.test_catches_a_violation_written_through_the_shell` | `post_bash_catches_a_violation_written_through_the_shell` | `hook:post-bash:nothing-changed`, `violation-through-the-shell` |
| `PostBashTest.test_shell_symlink_is_checked_where_it_sits_and_a_loop_does_not_stop_the_check` | `links::a_shell_made_link_is_checked_where_it_sits_and_a_loop_does_not_stop_the_check` | `hook:post-bash:link-and-loop` |
| `PostBashWithoutCommitTest.test_new_repo_without_commits_still_gets_checked` | `post_bash_checks_a_new_repo_that_has_no_commit_yet` | `hook:post-bash:no-commit-yet` |
| `SessionStartTest.test_injects_guidance_only_inside_a_service` | `session_start_gives_guidance_only_inside_a_service` | `hook:session-start:inside-a-service`, `outside` |

달라진 점이 있는 대응이다.

- `test_reports_typescript_violation_through_the_compiler` 는 Node 의 TypeScript 컴파일러가 있어야 통과한다. Rust 테스트도 같다(2026-12-22. Rust 판도 node 와 `typescript` 패키지로 읽는다. `Design/bcode-rust.md` 7.3절). node 가 없는 PATH 에서는 두 판 모두 "node 를 찾지 못해" 를 알리고 2 로 끝난다.
- `test_reports_violation_when_the_path_is_typed_in_other_case` 와 `test_unicode_normalization_of_the_path_does_not_crash` 는 두 판 모두 대소문자나 유니코드 정규화를 구분하지 않는 볼륨에서만 단언한다. 구분하는 볼륨(Linux 러너)에서는 단언 없이 끝난다.
- `test_file_outside_any_service_is_ignored` 는 두 판 모두 임시 폴더 위에 `archcheck.toml` 이 있으면 단언 없이 끝난다.
- `session_start_gives_guidance_only_inside_a_service` 는 Python 테스트보다 하나를 더 본다. 안내의 "규칙 원천" 경로가 레포의 `rules/rules.toml` 이다(unix 에서만 글자까지 견준다).

Python 판에 없고 Rust 판에만 있는 훅 테스트다.

| Rust 테스트 | 보는 것 |
|---|---|
| `guard_judges_powershell_commands_too` | 도구 이름이 `PowerShell` 인 셸 명령과 백슬래시 경로를 판정한다 |
| `guard_reads_past_a_hash_inside_a_word` | `echo a#b; cat .env` 를 막는다. Python 판은 통과시킨다(의도된 차이 `shell-comment`) |
| `guard_folds_case_so_a_capitalised_name_does_not_slip_through` | `cat .ENV`, `Dist.P12` 를 막는다. Python 판은 Windows 밖에서 통과시킨다(의도된 차이 `guard-case-fold`) |
| `guard_blocks_when_it_cannot_read_the_event` | 빈 입력, 깨진 JSON, 글이 아닌 `file_path` 를 막고 2 로 끝난다. Python 판은 추적 출력과 1 이다 |
| `guard_passes_a_tool_call_that_names_no_file` | 경로가 없는 도구 호출은 통과한다 |
| `guard_resolves_a_relative_path_from_the_event_cwd` | 상대 경로를 이벤트의 `cwd` 기준으로 풀고 `notebook_path` 도 읽는다 |
| `links::a_link_to_a_secret_file_that_does_not_exist_yet_is_blocked` | 아직 없는 `.env` 를 가리키는 링크에 쓰는 것을 막는다(2차 리뷰 4번) |
| `post_edit_ignores_a_file_that_is_gone` | 없는 파일은 조용히 지나간다 |
| `post_bash_checks_only_what_changed_and_reads_names_git_would_quote` | 커밋된 위반은 보지 않고, git 이 따옴표로 감싸는 한글 이름의 새 파일은 본다(의도된 차이 `git-names-exact`) |
| `post_bash_checks_the_whole_repo_when_git_is_missing` | PATH 에 git 이 없으면 레포 전체를 검사한다 |
| `post_bash_finds_changes_when_the_service_sits_below_the_git_top` | 서비스가 git 레포의 하위 폴더에 있어도 그 안의 바뀐 파일과 새 파일을 찾고, 서비스 밖의 변경은 문제 삼지 않는다 |
| `post_bash_reports_a_broken_config` | 깨진 설정은 A11 이다 |
| `an_unknown_hook_name_is_a_usage_error` | 모르는 훅 이름은 쓰는 법을 쓰고 2 로 끝난다 |
| `a_structure_hook_reports_an_event_it_cannot_read` | 깨진 이벤트는 "검사하지 못했다"를 쓰고 2 로 끝난다 |

`LockedConfigTest`(구조를 지키는 설정은 사람에게 묻는다, A13)의 대응이다. 도메인 판정은 `crates/guard/domain/tests/judge.rs` 의 `a_locked_file_is_asked_about_only_when_edited_in_a_governed_repo`, `common_shell_writes_to_a_locked_file_are_recognised` 도 본다.

| Python 테스트 | Rust 테스트 | diff_cli 시나리오 |
|---|---|---|
| `test_editing_asks`, `test_shell_writes_ask` | `guard_asks_a_person_before_the_structure_settings_change` | `hook:guard:locked-edit-`, `locked-bash-` 로 시작하는 것들 |
| `test_a_shell_outside_the_repo_asks_about_a_file_inside_it` | | `hook:guard:locked-bash-from-outside` |
| `test_a_path_that_cannot_be_looked_at_does_not_break_the_guard` | | `hook:guard:locked-bash-unknowable-` 로 시작하는 것들 |
| `test_reading_and_other_repos_do_not_ask` | `guard_does_not_ask_when_reading_or_outside_a_governed_repo` | `hook:guard:locked-read` |

`PromptTest` 의 대응이다.

| Python 테스트 | Rust 테스트 | diff_cli 시나리오 |
|---|---|---|
| `test_every_message_points_at_mode_only_inside_a_service` | `every_message_points_at_mode_only_inside_a_service_and_is_never_blocked` | `hook:prompt:inside-a-service`, `outside` |
| `test_a_folder_that_cannot_be_read_says_nothing` | | `hook:prompt:link-loop`, `below-a-link-loop`, `name-too-long`, `path-too-long`, `not-there`, `a-file` |
| `test_a_failure_never_blocks_the_message` | `every_message_points_at_mode_only_inside_a_service_and_is_never_blocked`(깨진 입력은 1) | |
| `test_the_command_in_the_plugin_never_blocks_even_when_the_plugin_folder_is_gone` | 없다. `hooks.json` 은 아직 Python 판을 부른다 | |

## tests/test_evidence.py

`scripts/evidence.sh` 에서 Rust 로 옮긴 것은 병합 확인(`gate`, `bcode hook merge-gate`)과 리뷰 판정(`passed()`, `bcode review-verdict`) 둘이다. 기록을 남기고 보이고 합치는 `run`, `saw`, `reviewed`, `show`, `merge` 는 셸 스크립트에 남아 있어 Rust 테스트가 없다. Rust 테스트는 `crates/app/tests/merge_gate.rs` 에 있다.

| Python 테스트 | Rust 테스트 | diff_cli 시나리오 |
|---|---|---|
| `test_a_merge_around_the_records_is_asked` | `a_merge_around_the_records_is_asked`, `a_command_that_may_concern_another_repo_is_asked` | `hook:merge-gate:used-<번호>`, `outside-<번호>` |
| `test_other_commands_and_other_repos_are_left_alone` 의 훅 부분 | `other_commands_and_other_repos_are_left_alone`, `a_command_that_may_concern_another_repo_is_asked`, `an_unreadable_event_is_asked_only_when_it_mentions_gh` | `hook:merge-gate:used-<번호>`, `unused-<번호>`, `bare-gh`, `input-is-text`, `command-is-list` |
| `test_only_a_clear_pass_is_recorded` 의 판정 | `only_a_clear_pass_passes` | `cli:review-verdict:<번호>` |
| `test_a_pr_is_merged_only_with_both_records_for_exactly_this_code`, `test_records_survive_when_only_the_commit_changes`, `test_the_right_pr_is_looked_up`, `test_a_failure_or_a_dirty_folder_is_not_recorded`, `test_what_was_run_and_seen_is_shown`, 위 두 테스트의 `merge` 부분 | 없다(옮기지 않은 동작) | |

Python 판에 없고 Rust 판에만 있는 테스트는 `long_commands_are_judged_within_a_second`(긴 명령도 1초 안에 판정한다)와 `a_wrong_call_is_2_and_a_missing_report_is_1`(`review-verdict` 의 잘못된 호출과 없는 보고서)이다.

## tests/test_new_service.py

테스트 함수 12개(이번에 더한 둘 포함) 가운데 11개에 대응하는 Rust 테스트가 있다. 하나(`test_requires_the_github_org`)는 동작을 일부러 바꿨으므로 반대 방향의 테스트가 대신한다.

| Python 테스트 | Rust 테스트 | diff_cli 시나리오 |
|---|---|---|
| `test_new_repo_passes_the_structure_check_before_any_code_exists` | `a_new_repo_passes_the_structure_check_before_any_code_exists` | `new-service:fresh` |
| `test_writes_claude_settings_only_when_asked` | `writes_claude_settings_only_when_asked` | `new-service:with-claude-settings` |
| `test_rerun_with_claude_settings_adds_only_the_settings_file` | `a_rerun_with_claude_settings_adds_only_the_settings_file` | `new-service:rerun-adds-settings` |
| `test_rerun_with_different_inputs_changes_nothing` | `a_rerun_with_different_inputs_changes_nothing` | `new-service:rerun-different-inputs` |
| `test_rejects_unsafe_inputs_without_writing_anything` (입력 4개) | `unsafe_inputs_are_rejected_without_writing_anything` (같은 4개와 둘 더) | `new-service:unsafe-root-parent`, `unsafe-root-absolute`, `unsafe-root-backslash`, `unsafe-harness-ref` |
| `test_text_that_cannot_be_utf8_leaves_nothing_behind` | `text_that_is_not_utf8_leaves_nothing_behind` | |
| `test_a_file_that_fails_mid_write_leaves_nothing_behind` | `a_file_that_fails_midway_leaves_nothing_behind` | `new-service:folder-cannot-be-made` |
| `test_a_folder_that_cannot_be_made_leaves_nothing_behind` (이번에 더함) | `a_file_that_fails_midway_leaves_nothing_behind` | `new-service:folder-cannot-be-made` |
| `test_a_failing_structure_check_after_creation_keeps_the_files` (이번에 더함) | `a_failing_structure_check_after_creation_keeps_the_files` | `new-service:check-fails-after-creation` |
| `test_requires_the_github_org` | `the_github_org_defaults_to_the_public_home_of_blueprint` (반대 동작) | |
| `test_never_overwrites_an_existing_repo` | `never_overwrites_an_existing_repo` | `new-service:existing-file` |
| `test_rejects_a_context_name_that_breaks_the_naming_rule` | `rejects_a_context_name_that_breaks_the_naming_rule` | `new-service:bad-context-name` |

달라진 점이 있는 대응이다.

- **`test_requires_the_github_org`.** Python 판은 `--org` 가 없으면 실패한다. Rust 판은 `ghingtae` 를 기본값으로 쓴다(이번 작업의 지시). 그래서 "없으면 실패한다"가 아니라 "없으면 `ghingtae/tool-rust-blueprint-bcode` 를 가리키는 워크플로를 만든다"를 본다. 두 판의 출력을 견주는 시나리오는 두지 않았다.
- **`test_a_file_that_fails_mid_write_leaves_nothing_behind`.** Python 테스트는 `builtins.open` 을 바꿔 `CLAUDE.md` 를 쓰는 도중의 `OSError` 를 지어낸다. Rust 에서는 프로세스 밖에서 쓰기 실패를 지어낼 수 없다. 대신 실제 실패를 만든다. `.github` 자리에 파일을 두면 `.github/workflows` 아래에 만들지 못한다. 실패한 뒤 폴더에 `.github` 말고는 아무것도 없는지 본다(Rust 판은 만들기 전에 거칠 자리를 모두 살펴 이 실패를 알고, 앞의 두 파일을 만들지 않는다). 같은 시나리오를 Python 판에도 `test_a_folder_that_cannot_be_made_leaves_nothing_behind` 로 더해 두 판을 같은 입력으로 견준다. 쓰는 도중(파일은 열렸고 `write` 가 실패)의 실패는 Rust 판에서 실행 파일 수준으로 확인하지 못했다. Rust 판은 그때 만든 것을 지우지 않고 알린다(27차 리뷰 뒤. 설계 부록 AA 3, 4, 7번). 그 갈래는 `scaffold-application` 의 `a_failure_while_creating_is_reported_and_the_check_does_not_run`(가짜 포트), `scaffold-outbound` 의 `a_failure_before_anything_is_placed_leaves_the_folder_as_it_was`(실제 폴더, 만들기 전의 실패), `a_folder_that_cannot_be_written_keeps_what_was_made_before_it`(실제 폴더, 만드는 도중의 실패), `a_file_that_could_not_be_filled_is_reported_as_left_partial`(쓰기 실패를 넣어 본다)가 나눠 본다.
- **`test_a_failing_structure_check_after_creation_keeps_the_files`.** 설계 10절이 "테스트가 두 판 모두에 없다"고 적은 경로다. 두 판에 함께 더했다. 기존 소스에 위반이 있는 폴더에 만들면 파일 넷을 남기고 A08 을 보고하며 1 로 끝난다.
- **`text_that_is_not_utf8_leaves_nothing_behind`.** 문구의 꼬리가 다르다(Python 은 `UnicodeEncodeError` 의 문장, Rust 는 옵션 이름). 두 판의 출력을 견주는 시나리오는 두지 않았다.

Python 판에 없고 Rust 판에만 있는 `new-service` 테스트다.

| Rust 테스트 | 보는 것 |
|---|---|
| `a_rerun_with_the_same_inputs_creates_nothing_and_still_passes` | 같은 입력으로 다시 돌리면 아무것도 만들지 않고 0 으로 끝난다(`new-service:rerun-same-inputs`) |
| `the_harness_version_defaults_to_the_one_in_the_template` | `--harness-ref` 가 없으면 `templates/arch.yml` 에 적힌 값이고, 만든 워크플로가 템플릿에서 조직만 바꾼 것과 바이트까지 같다 |
| `a_missing_required_option_is_a_usage_error_and_writes_nothing` | 꼭 필요한 옵션이 빠지면 쓰는 법을 쓰고 2 로 끝난다 |
| `a_python_version_the_checker_does_not_support_is_rejected` | `--python 3.99` 는 설정 규칙에 맞지 않아 아무것도 만들지 않는다 |

## tests/test_docs.py

글이 같은지는 두 판을 직접 견주는 `docs:` 시나리오 35개와 무작위 명세(`Parity/fuzz_docs.py`)가 본다. Rust 테스트는 흐름과 종료 코드를 본다.

| Python 테스트 | Rust 테스트 (`crates/app/tests/docs.rs`) | diff_cli 시나리오 |
|---|---|---|
| `test_a_repo_that_did_not_turn_it_on_is_left_alone`, `test_a_page_in_another_encoding_was_not_made_by_bcode` | `a_repo_that_did_not_turn_it_on_is_left_alone` | `docs:off`, `off-other-encoding`, `page-by-a-person` |
| `test_structure_follows_the_folders_and_ignores_local_files`, `test_every_context_needs_its_own_page`, `test_api_documents_say_what_the_server_says` | `a_made_page_passes_until_the_code_changes` | `docs:structure`, `domain-pages`, `api` |
| `test_a_rule_that_points_at_missing_code_is_caught` | `docs-domain` 의 `only_whole_code_spans_that_look_like_a_path_are_read` | `docs:domain-page-points-at-code`, `domain-page-other-encoding` |
| `test_an_edited_page_a_changed_spec_or_a_removed_spec_is_caught` | | `docs:api-page-edited`, `api-spec-removed` |
| `test_only_what_is_committed_counts` | `the_index_of_the_commit_being_made_decides_and_not_the_folder` | `docs:index`, `index-page-removed-from-folder`, `left-out` |
| `test_a_file_whose_name_alone_was_added_is_not_in_the_commit` | `a_file_whose_name_alone_was_added_is_not_in_the_commit` | `docs:name-added-only` |
| `test_folder_names_do_not_depend_on_the_computer` | | `docs:names-in-other-normalization` |
| `test_one_of_several_shapes_is_not_merged_into_one` | | `docs:api` |
| `test_a_true_schema_means_any_value` | `a_true_schema_means_any_value` | `docs:api` |
| `test_breaking_the_mark_or_removing_the_page_does_not_turn_it_off`, `test_a_made_page_that_broke_later_does_not_turn_it_off` | `a_made_page_that_broke_later_does_not_turn_it_off` | `docs:made-page-broken-later`, `made-page-with-a-bom` |
| `test_two_servers_in_one_repo_each_get_their_own` | | `docs:api-two-servers` |
| `test_a_broken_spec_is_an_error_and_not_an_empty_page` | `a_broken_spec_is_an_error_and_makes_nothing` | `docs:api-spec-` 로 시작하는 것들 |
| `test_windows_line_endings_and_a_lowercase_folder_do_not_matter` | | `docs:windows-line-endings`, `lowercase-folder` |

## tests/test_update_notice.py

Rust 테스트는 `crates/app/tests/update.rs` 에 있다. 가짜 curl 이 셸 스크립트라 Windows 에서는 돌지 않는다.

| Python 테스트 | Rust 테스트 | diff_cli 시나리오 |
|---|---|---|
| `test_a_newer_version_is_announced_to_the_user` | `a_newer_version_is_announced_to_the_user` | `update:newer-then-older-then-offline` |
| `test_the_same_or_an_older_version_says_nothing` | `the_same_or_an_older_version_says_nothing` | `update:same-and-older` |
| `test_versions_are_compared_as_numbers` | `versions_are_compared_as_numbers` |  |
| `test_an_unreadable_own_version_says_nothing` | `an_unreadable_own_version_says_nothing` | `update:own-version-unreadable` |
| `test_failures_and_broken_answers_say_nothing` | `failures_and_broken_answers_say_nothing` | `update:broken-answers` |
| `test_the_session_never_waits_for_the_network` | `the_session_never_waits_for_the_network` | `update:notice-without-a-record` |
| `test_asks_once_a_day_even_when_offline` | `asks_once_a_day_even_when_offline` | `update:once-a-day` |
| `test_a_later_failure_keeps_the_earlier_answer` | `a_later_failure_keeps_the_earlier_answer` | `update:newer-then-older-then-offline` |
| `test_other_files_in_the_record_are_ignored` | `other_files_in_the_record_are_ignored` |  |
| `test_a_late_older_answer_does_not_replace_a_newer_one` | `a_late_older_answer_does_not_replace_a_newer_one` | `update:newer-then-older-then-offline` |
| `test_a_missing_manifest_says_nothing` | `a_missing_manifest_says_nothing` | `update:manifest-is-missing` |
| `test_a_fork_asks_its_own_repository_even_right_after_the_original_failed` | `a_fork_asks_its_own_repository_even_right_after_the_original_failed` |  |
| `test_windows_runs_only_the_system_curl` | `windows_runs_only_the_system_curl` (`crates/update/adapter/outbound/tests/curl.rs`) |  |
| `test_ignores_the_users_curl_settings` | `asks_with_fixed_arguments_and_without_the_users_curl_settings` |  |
| `test_respects_the_setting_that_turns_off_extra_traffic` | `respects_the_setting_that_turns_off_extra_traffic` | `update:traffic-turned-off` |
| `test_the_plugin_refreshes_in_the_background` | 없다. `hooks.json` 은 아직 Python 판을 부른다 |  |

## 계층별 테스트

실행 파일 수준 말고, 방법론 9.6절의 계층별 테스트가 본 것이다.

| crate | 파일 | 수 | 보는 것 |
|---|---|---|---|
| `guard-domain` | `src/shell.rs`, `tests/judge.rs` | 11 | 셸 낱말 가르기(Python `shlex` 와 대조한 표), A09·A10 판정, 대소문자, PowerShell |
| `guard-outbound` | `src/lib.rs` | 2 | `generated` 만 읽기. 다른 키가 틀려도 읽고, 깨진 파일은 빈 목록이 아니라 읽지 못함 |
| `structure-application` | `tests/hook.rs` | 5 | 훅 유스케이스의 흐름(가짜 포트). 없는 파일, 깨진 설정, 바뀐 파일만, 모르면 전체 |
| `scaffold-domain` | `src/render.rs`, `tests/plan.rs` | 7 | 설정과 안내 문서의 글, 입력 검증, 기본 버전, 무엇을 만들지 |
| `scaffold-application` | `tests/create.rs` | 5 | 유스케이스가 어느 단계에서 멈추는지(가짜 포트) |
| `scaffold-outbound` | `src/lib.rs`, `tests/files.rs` | 6 | 템플릿 채우기, 실제 폴더에 만들어 놓기 |
| `bcode` | `tests/hooks.rs`, `tests/new_service.rs`, `tests/version.rs`, `tests/check.rs` | 69 | 실행 파일의 종료 코드와 출력 |

## 3·4·5차 독립 리뷰 뒤에 더한 테스트

Python 판에 대응하는 테스트가 없는 것들이다. 리뷰가 든 입력을 재현하려고 새로 썼다. 지적과 테스트의 대응은 `Design/bcode-rust.md` 의 부록 D, E, F 에 있다. 세 번째 열은 두 판을 직접 견주는 자리다. 비어 있으면 Rust 테스트만 있다.

| 무엇을 보나 | 테스트 | 두 판을 견주는 자리 |
|---|---|---|
| TypeScript, JavaScript 의 의존, 빈 catch, 문법 오류(JSDoc 포함) | 컴파일러의 결과를 옮기는 일은 `crates/structure/adapter/outbound/src/tsc.rs` 의 단위 테스트. 루트마다 한 번 부르고, 없는 컴파일러는 다시 묻지 않고, 실패한 실행은 파일마다 다시 묻는 흐름은 `crates/structure/application/tests/check.rs`. 실제 node 로는 `crates/app/tests/check.rs` 의 `a_typescript_syntax_error_is_a12_and_an_empty_catch_is_l01`, `the_typescript_package_is_found_in_the_service_or_reported_missing`, `a_file_that_crashes_the_compiler_fails_the_run_and_the_rest_is_still_judged` | fixture `typescript`, `typescript_edge` 와 `Parity/diff_cli.py` 의 `cli:` TypeScript 시나리오. 앞 판의 JSDoc, 원문 읽기 테스트(`raw_scan.rs`, `jsdoc.rs`, `script.rs`, `js_depth.rs`, `fuzz_jsdoc.py`)는 2026-12-22 에 그 코드와 함께 지웠다 |
| CR 만 쓰는 Kotlin, Swift | `line_based.rs` `a_lone_carriage_return_ends_a_line` | fixture `kotlin_edge` 의 `CrOnly.kt`, `swift_edge` 의 `CrOnly.swift` |
| Python 들여쓰기 100단 | `python.rs` `indentation_past_cpython_s_limit_is_refused` | fixture `python_edge` 의 `indent100.py` |
| 읽는 사이에 사라진 상위 `Cargo.toml` | `cargo.rs` `a_manifest_above_that_vanishes_between_the_check_and_the_read_is_a_failure` | |
| UTF-8 이 아닌 파일 이름 | `structure-application` 의 `check.rs` 단위 테스트, `crates/app/tests/check.rs` `on_unix::a_file_whose_name_is_not_utf8_is_checked`(macOS 에서는 건너뛴다) | |
| 순환 링크를 파일로 지정 | `crates/app/tests/check.rs` `on_unix::a_link_loop_named_as_a_file_is_skipped_like_in_a_whole_check` | `hook:post-bash:link-and-loop` |
| guard 의 셸 낱말(연산자 뒤의 주석, 낱말 중간의 `#`, 경로 표기) | `crates/guard/domain/tests/judge.rs`, `src/shell.rs` 의 단위 테스트 | `hook:guard:bash-comment-after-semicolon`, `bash-comment-after-pipe`, `bash-hash-ends-word`(두 판이 같다), `bash-operator-glued-to-path`, `bash-dot-segment-in-path`(Rust 만 막는다, 미승인), `Parity/fuzz_guard.py` |
| guard 의 패턴 일치(대소문자, `\` 구분자) | `judge.rs` `folding_case_never_drops_a_match_the_pattern_had_as_written`, `a_generated_pattern_written_with_backslashes_still_protects` | |
| 이벤트의 꼴이 아닌 JSON, 닫힌 stderr, `diff.relative` | `crates/app/tests/hooks.rs` `hooks_refuse_json_that_is_not_shaped_like_an_event`, `links::a_hook_still_exits_two_when_stdin_cannot_be_read_and_stderr_is_closed`, `post_bash_finds_tracked_changes_when_git_is_set_to_print_relative_names` | |
| `new-service` 의 특수 파일, 링크, 놓는 도중의 실패 | `crates/scaffold/adapter/outbound/tests/files.rs` 와 그 안의 `on_unix` | |
| `build.rs` 가 다시 도는 조건 | `crates/app/tests/build_watch.rs` | |
| 동등성 비교기의 판정 | `tests/test_diff_cli.py`(Python) | |
| 1층 비교기의 승인된 표 판정 | `tests/test_compare.py`(Python) | |
| 배포 워크플로의 순서 | `tests/test_release_workflow.py`(Python. 워크플로를 돌리지 않는다. 글의 순서를 보고, 해시 대조와 공개 단계의 스크립트를 뽑아 가짜 `git`, `gh` 로 돌린다) | |
