// 清理 Rust 构建产物中「删了也不影响下次增量构建正确性」的部分。
// 默认只删 incremental / flycheck / examples：这些都是可再生的中间缓存，
// 删除后下次 `cargo build` 会当作非增量编译，但依赖产物（deps）保留，不必全量重编。
// 传 --all 则等价于 `cargo clean`，清掉整个 target（下次构建会全量重编）。
import { rmSync, statSync, readdirSync, existsSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { dirname, join, resolve } from "node:path";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const targetDir = join(root, "src-tauri", "target");

function sizeOf(path) {
  let total = 0;
  const stack = [path];
  while (stack.length) {
    const current = stack.pop();
    let stat;
    try {
      stat = statSync(current);
    } catch {
      continue;
    }
    if (stat.isDirectory()) {
      for (const name of readdirSync(current)) stack.push(join(current, name));
    } else {
      total += stat.size;
    }
  }
  return total;
}

const mb = (bytes) => `${(bytes / 1024 / 1024).toFixed(1)} MB`;

if (process.argv.includes("--all")) {
  const before = sizeOf(targetDir);
  execFileSync("cargo", ["clean"], { cwd: join(root, "src-tauri"), stdio: "inherit" });
  console.log(`[clean-rust] 已清空 target，释放 ${mb(before)}`);
  process.exit(0);
}

const candidates = [
  join(targetDir, "debug", "incremental"),
  join(targetDir, "debug", "examples"),
  join(targetDir, "flycheck0"),
];

let freed = 0;
for (const path of candidates) {
  if (!existsSync(path)) continue;
  const size = sizeOf(path);
  rmSync(path, { recursive: true, force: true });
  freed += size;
  console.log(`[clean-rust] 删除 ${path.replace(root + "/", "")} (${mb(size)})`);
}

console.log(freed ? `[clean-rust] 共释放 ${mb(freed)}` : "[clean-rust] 没有需要清理的缓存");
