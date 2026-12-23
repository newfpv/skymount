// Build the patched rclone and fetch the unmodified WinFsp installer for Windows x64.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const bin = join(root, "src-tauri", "bin");
const patch = join(root, "rclone-patch", "skymount-rclone.patch");
const tag = "v1.76.0";
const commit = "e982ff36668f5130d94b4f70409babb3d964df42";
const winfsp = "https://github.com/winfsp/winfsp/releases/download/v2.2/winfsp-2.2.26323.msi";
const expected = "36ce01f9eedbbe6842b7fb4bedc79d7d4f71983e8aceb6877b46a07b331c7e19";
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

if (process.platform !== "win32" || process.arch !== "x64") {
  throw new Error("Run this script with Node.js x64 on Windows.");
}

const temp = realpathSync(tmpdir());
const work = mkdtempSync(join(temp, "skymount-"));
const source = join(work, "rclone");
const go = (...args) => execFileSync("go", args, {
  cwd: source, stdio: "inherit",
  env: { ...process.env, CGO_ENABLED: "0", GOOS: "windows", GOARCH: "amd64", GOWORK: "off" },
});

try {
  console.log("Verifying WinFsp 2.2.26323");
  const msi = join(bin, "winfsp.msi");
  let bytes = existsSync(msi) ? readFileSync(msi) : null;
  if (!bytes || sha256(bytes) !== expected) {
    const response = await fetch(winfsp);
    if (!response.ok) throw new Error("WinFsp download failed with HTTP " + response.status);
    bytes = Buffer.from(await response.arrayBuffer());
    if (sha256(bytes) !== expected) throw new Error("WinFsp SHA-256 mismatch");
    writeFileSync(join(work, "winfsp.msi"), bytes);
  }

  console.log("Checking out rclone " + tag);
  execFileSync("git", [
    "clone", "--quiet", "-c", "core.autocrlf=false", "--depth", "1", "--branch", tag,
    "https://github.com/rclone/rclone.git", source,
  ], { stdio: "inherit" });
  const head = execFileSync("git", ["rev-parse", "HEAD"], { cwd: source, encoding: "utf8" }).trim();
  if (head !== commit) throw new Error("Unexpected rclone commit " + head);
  execFileSync("git", ["apply", "--index", patch], { cwd: source, stdio: "inherit" });
  const exe = join(work, "rclone.exe");
  go("build", "-mod=readonly", "-tags", "cmount", "-trimpath",
    "-ldflags", "-s -w -X github.com/rclone/rclone/fs.Version=" + tag + "-skymount", "-o", exe, ".");
  if (process.argv.includes("--test")) {
    go("test", "-mod=readonly", "-p", "1", "-count=1", "./fs/chunkedreader", "./vfs", "./vfs/vfscache", "./vfs/vfscache/writeback");
    go("test", "-mod=readonly", "-tags", "cmount", "-count=1", "-run", "TestWinNames", "./cmd/cmount");
  }
  execFileSync(exe, ["version"], { stdio: "inherit" });
  mkdirSync(bin, { recursive: true });
  if (existsSync(join(work, "winfsp.msi"))) copyFileSync(join(work, "winfsp.msi"), msi);
  copyFileSync(exe, join(bin, "rclone.exe"));
  console.log("Ready in src-tauri/bin");
} finally {
  if (dirname(work) === temp && realpathSync(work) === work) {
    rmSync(work, { recursive: true, force: true, maxRetries: 3 });
  }
}
