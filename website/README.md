# Video Sync website

From this directory, run the following with Node.js 22.18+ and Python 3.

```sh
npm ci
npm run build
npm run preview
```

Open http://127.0.0.1:4173/ and refresh after rebuilding. Publish only
`dist/` to a static host. Enable compression for HTML, CSS and SVG.

React renders the pages and the customized shadcn/ui Button to HTML at
build time. Tailwind generates a minified stylesheet. The FAQ uses native
HTML disclosure controls. Only pages with prices load `public/currency.js`.
It suggests a currency from the browser locale’s region and lets visitors
choose another. No location or rate service is called. Unsupported regions
and browsers without JavaScript get Australian prices.

Update the AUD prices, supplier dates and currency table in `src/costs.tsx`.
Keep `rateDate` in sync with the [RBA rates](https://www.rba.gov.au/statistics/frequency/exchange-rates.html)
in foreign currency units per Australian dollar.

- Edit the homepage and setup guide in `src/site.tsx`. Start for free links
  to the guide until a public installer download is available.
- Replace the generated forest placeholder in `public/` with two WebP
  versions of the same wide crop. Keep the filenames and dimensions
  (1088 × 204 and 2160 × 405). Each display shows one third of the image.
- Update the figure's accessible description when changing the artwork.

## Search and publishing

Set `SITE_URL` to the public HTTPS origin in your hosting provider’s build
environment and run `npm run build`. Serve `dist/` at the domain root.
The build uses the origin for canonical URLs, social metadata, the sitemap
and its robots.txt entry. Local builds omit these absolute URLs unless
the variable is set. Keep the published page URLs consistent with the
links in the sitemap, including the .html suffix.

The homepage contains SoftwareApplication JSON-LD. The comparison pages,
their titles, descriptions and references live in `src/comparisons.tsx`.
Each entry creates a static page, homepage link and related links.
Check the linked vendor documentation when updating comparisons.
