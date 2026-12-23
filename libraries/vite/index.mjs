import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const BCODE = fileURLToPath(new URL(`../../bin/bcode${process.platform === "win32" ? ".exe" : ""}`, import.meta.url));

export function bcode() {
  let root;
  return {
    name: "bcode",
    apply: "build",
    configResolved(config) {
      root = config.root;
    },
    buildStart() {
      const run = spawnSync(BCODE, ["check", "--config", join(root, "archcheck.toml")], { cwd: root, encoding: "utf8" });
      if (run.error) this.error(`구조를 검사하지 못했습니다. ${run.error.message}`);
      if (run.status !== 0) this.error(`구조 검사를 통과하지 못했습니다.\n${run.stdout}${run.stderr}`);
    },
  };
}
