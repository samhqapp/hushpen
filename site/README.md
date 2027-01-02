# Hushpen website
The public folder is the site source; no build or dependencies are needed.
Static preview: `python3 site/preview.py 4821` (serves `/benchmarks` from `benchmarks.html`, like the live site)
Open `http://127.0.0.1:4821/`; downloads fall back to GitHub without the API.
Full preview: `cd site/worker && npx wrangler dev --port 4822`
Open `http://127.0.0.1:4822/` for live release data and static assets.
Run Worker checks: `node --test site/worker/test/releases.test.mjs`
Run SEO checks: `node site/scripts/verify_seo.mjs` (add `--write` after a release or a Q&A edit to rebuild the JSON-LD)
Benchmark numbers: all of them are in `site/bench.json`. `node site/scripts/bench.mjs` writes them into the pages, charts, `llms.txt` and JSON-LD.
Show another release: `node site/scripts/bench.mjs 2.9.0`, and back with `node site/scripts/bench.mjs 2.8.0`. A release with `"over"` lists only the models that changed; the others come from the release it names. Each build has its own speech memory readings in `speech`. Leave an unmeasured model out of that list to keep its cell empty.
New results of the test: `node site/scripts/bench.mjs import <summary.json> <apps.json>`. For a release that combines measured builds, record `timingBuild` and `memoryBuild` in `site/bench.json` so imports and the method page identify the source of each figure.
Deploy: commit, then run the website deploy script. It ships the committed `site/public/` and runs `site/worker/src/index.js` for `/api/releases.json`.
Live site: <https://hushpen.samhq.app/>.
Release data caches for ten minutes; GitHub errors use the last good copy for up to seven days.
