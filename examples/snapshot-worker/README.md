# snapshot-worker

Minimal Cloudflare Worker that returns a kestrel-loom chart as `image/svg+xml` — no browser,
no canvas. See [docs/guides/snapshots.md](../../docs/guides/snapshots.md).

```sh
./build-wasm.sh              # repo root: builds ./pkg
cd examples/snapshot-worker
npx wrangler dev             # wrangler is not a dependency of this repo
curl 'http://localhost:8787/?width=800&height=450' > chart.svg
```

`POST` a snapshot description as JSON to render your own data.
