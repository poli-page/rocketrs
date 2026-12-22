import { defineConfig } from 'astro/config';
import { fileURLToPath } from 'node:url';
import mdx from '@astrojs/mdx';
import starlight from '@astrojs/starlight';
import { unified } from '@astrojs/markdown-remark';

import {
  polipagePreset,
  enforcePageShape,
  canonicalSlugs,
} from './src/preset/index.js';
import { PROFILES } from './src/preset/profiles.js';
import { withTheme } from './src/preset/theme/with-theme.js';
import { rehypeInlineCodeBreaks } from './src/preset/theme/inline-code-breaks.js';

// The preset lives at docs/src/preset/. It's vendored from the
// sdk-docs-preset reference repo; see docs/src/preset/README.md.
// The `@preset` alias is what every MDX file uses to import shared
// components (e.g. `@preset/components/ApiKeyCallout.astro`) and the
// shared CSS path (`@preset/styles/poli-page.css`).
const presetRoot = fileURLToPath(new URL('./src/preset', import.meta.url));

// The site has no home page (`/` redirects to the Install page), but the
// preset's integration profile requires `index.mdx`. The preset is vendored and
// not edited, so the lint runs on a copy of the profile without that one page.
PROFILES['integration-no-home'] = {
  ...PROFILES.integration,
  requiredPages: PROFILES.integration.requiredPages.filter((page) => page !== 'index.mdx'),
};

// The page-set lint, with the integration profile minus the home page. It goes
// in both places: `markdown.processor` lints `.md` pages, `mdx()` lints `.mdx` pages.
const lint = [enforcePageShape, [canonicalSlugs, { profile: 'integration-no-home' }]];

// Run `astro build` from this folder (`npm run build` in docs/): the preset
// and the lint read the pages from the working directory.
export default defineConfig({
  site: 'https://poli-page.github.io',
  base: '/rocketrs',
  // The site has no home page: `/` opens the Install page.
  redirects: { '/': '/rocketrs/getting-started/install/' },
  vite: {
    resolve: {
      alias: { '@preset': presetRoot },
    },
  },
  markdown: {
    // The theme's inline-code breaks, for `.md` and `.mdx` pages: `mdx()` inherits these
    // rehype plugins. Do not add `rehypePlugins` to `mdx()`: it would replace the list,
    // and drop the ones Starlight and Expressive Code add to it.
    processor: unified({ remarkPlugins: lint, rehypePlugins: [rehypeInlineCodeBreaks] }),
  },
  integrations: [
    starlight(
      withTheme(
        polipagePreset({
          profile: 'integration',
          framework: 'Rocket',
          repo: 'poli-page/rocketrs',
        }),
      ),
    ),
    // After starlight(), so Starlight uses this mdx() instead of its own.
    mdx({ optimize: true, gfm: true, remarkPlugins: lint }),
  ],
});
