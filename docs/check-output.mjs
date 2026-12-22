// Runs after `astro build` (npm's `postbuild`). A Markdown plugin can drop out of
// the pages while the build still passes, so this looks for each one's output.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const dist = fileURLToPath(new URL('./dist', import.meta.url));

// HTML only: the built CSS names these whether or not the plugins ran.
const pages = readdirSync(dist, { recursive: true })
  .filter((file) => file.endsWith('.html'))
  .map((file) => readFileSync(join(dist, file), 'utf8'));

const markers = {
  "the theme's inline-code breaks": /<code\b[^>]*\sdata-breaks\b/,
  'Expressive Code blocks': /class="expressive-code[ "]/,
  "Starlight's heading anchor links": /class="sl-anchor-link[ "]/,
};

const missing = Object.entries(markers)
  .filter(([, marker]) => !pages.some((page) => marker.test(page)))
  .map(([name]) => name);

if (missing.length > 0) {
  console.error(`check-output: no built page has ${missing.join(', ')}. See astro.config.mjs.`);
  process.exit(1);
}
