#!/usr/bin/env node
// package.json 의 scripts 가 부르는 bcode 명령. bin/bcode 는 셸 스크립트라 Windows 의 npm 이 바로 부르지 못한다.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const bcode = fileURLToPath(new URL(`../../bin/bcode${process.platform === "win32" ? ".exe" : ""}`, import.meta.url));
const run = spawnSync(bcode, process.argv.slice(2), { stdio: "inherit" });
if (run.error) console.error(`bcode 를 실행하지 못했습니다. ${run.error.message}`);
process.exitCode = run.status ?? 1;
