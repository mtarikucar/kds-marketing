# Where Store modules run

A Cloudflare Worker that runs the closed box of `crates/adapters/jt_own_box`, compiled to WebAssembly,
once per job. ADR 0006 says why. `src/index.js` begins with the protocol; its other side is
`crates/adapters/jt_own_code/src/away.rs`.

Each taking of a Store module is a Durable Object of its own in the EU. It keeps nothing: the records come
with the job and go back with the answer. Each job starts the box with memory nobody used before.

```sh
WASI_SDK=/path/to/wasi-sdk-25 ./build.sh   # dist/box.wasm; needs `rustup target add wasm32-wasip1`
npm ci && npm test                         # in Cloudflare's own runtime, on this machine
npm run serve                              # the same on port 8791, for the ignored test in jt_own_code
```

CI does all of this in the `modules` job and puts the Worker up after a merge
(`.github/workflows/rust.yml`, `deploy-modules`). It needs one repository secret, `CLOUDFLARE_API_TOKEN`
(template "Edit Cloudflare Workers"). The key the server and the Worker share is made from it, so nobody
has to write one down; a new token means a new key on both sides with the next deploy. Without the
secret, and whenever the Worker does not answer, Store modules run in the closed box on the server.
