// Cargo runner for wasm32-wasip1 test binaries: runs one under Node's WASI
// so the sim's determinism test executes as wasm ([ARCH-064], spec 12 §3.3
// item 3). `just test-wasm` sets it as CARGO_TARGET_WASM32_WASIP1_RUNNER.
// The host root is preopened as `/` so tests can read content/base by its
// absolute path (CARGO_MANIFEST_DIR), exactly as they do natively.
import { readFile } from 'node:fs/promises';
import { argv, exit } from 'node:process';
import { WASI } from 'node:wasi';

const [wasmPath, ...args] = argv.slice(2);
const wasi = new WASI({
  version: 'preview1',
  args: [wasmPath, ...args],
  env: {},
  preopens: { '/': '/' },
  returnOnExit: true,
});
const module = await WebAssembly.compile(await readFile(wasmPath));
const instance = await WebAssembly.instantiate(module, wasi.getImportObject());
exit(wasi.start(instance));
