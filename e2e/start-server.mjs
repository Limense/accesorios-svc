// Starts a brand-new shop for the tests: empty database, sample catalog, one
// admin (carla). Playwright runs this and waits for the port to answer.
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, rmSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "..");
const bin = process.env.SVC_BIN ?? resolve(root, "target/debug/accesorios-svc");
const data = resolve(here, ".data");
const port = process.env.E2E_PORT ?? "3100";

rmSync(data, { recursive: true, force: true });
mkdirSync(data, { recursive: true });

const env = {
  ...process.env,
  DATABASE_PATH: resolve(data, "store.db"),
  UPLOADS_DIR: resolve(data, "uploads"),
  ORIGINALS_DIR: resolve(data, "originals"),
  BIND_ADDR: `127.0.0.1:${port}`,
  RUST_LOG: "warn",
};

function run(args, input) {
  const r = spawnSync(bin, args, { cwd: root, env, input, encoding: "utf8" });
  if (r.status !== 0) {
    console.error(r.stdout, r.stderr);
    process.exit(1);
  }
}

run(["import", "examples/catalog.sample.json"]);
run(["create-user", "carla", "--password-stdin"], "correct-password-1\n");

const server = spawn(bin, ["serve"], { cwd: root, env, stdio: "inherit" });
const stop = () => server.kill("SIGTERM");
process.on("SIGTERM", stop);
process.on("SIGINT", stop);
server.on("exit", (code) => process.exit(code ?? 0));
