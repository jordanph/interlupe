import { topics } from "../src/help"
import { installerDownload } from "./download"
import React from "react"
import { renderToStaticMarkup } from "react-dom/server"
import { cpSync, rmSync, writeFileSync } from "node:fs"
import { Site, type Page } from "../src/site"
import { comparisons } from "../src/comparisons"

const pages: Page[] = [
  {
    file: "index.html",
    title: "Video Sync | Free Raspberry Pi video synchronization software",
    description: "Sync 1080p H.264 MP4 loops across up to 16 screens with free Mac software and Raspberry Pi Zero 2 W players. See hardware costs and setup guide.",
  },
  {
    file: "setup.html",
    title: "Getting started with Raspberry Pi video sync | Video Sync",
    description: "Set up free Video Sync software on your Mac, write a microSD card for each Raspberry Pi and start synchronized HDMI playback over Wi-Fi or Ethernet.",
  },
  ...topics.map(([topic, title, description]) => ({ file: topic + ".html", title: title + " | Video Sync", description, topic })),
  ...comparisons.map(item => ({
    file: `video-sync-vs-${item.slug}.html`,
    title: item.title,
    description: item.description,
    item,
  })),
]

const origin = process.env.SITE_URL ? new URL(process.env.SITE_URL) : undefined
if (origin && (origin.protocol !== "https:" || origin.href !== origin.origin + "/")) {
  throw new Error("SITE_URL must be an HTTPS origin without a path")
}

cpSync("public", "dist", { recursive: true })
const download = installerDownload()
const urls = []
for (const page of pages) {
  const canonical = origin && new URL(page.file === "index.html" ? "/" : page.file, origin).href
  if (canonical) urls.push(canonical)
  const html = renderToStaticMarkup(<Site download={download} page={page} canonical={canonical} />)
  writeFileSync(`dist/${page.file}`, "<!doctype html>" + html)
}

let robots = "User-agent: *\nAllow: /\n"
if (origin) {
  const entries = urls.map(url => `  <url><loc>${url}</loc></url>`).join("\n")
  writeFileSync("dist/sitemap.xml", `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${entries}
</urlset>
`)
  robots += `Sitemap: ${origin}sitemap.xml\n`
} else {
  rmSync("dist/sitemap.xml", { force: true })
}
writeFileSync("dist/robots.txt", robots)
