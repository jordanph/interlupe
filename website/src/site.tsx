import { HardwareCosts } from "./costs"
import { CompareLinks, ComparisonPage, type Comparison } from "./comparisons"
import React from "react"
import { ArrowDown, ArrowRight, ChevronDown, Film, MemoryStick, MonitorPlay } from "lucide-react"
import { Button } from "./components/ui/button"

const steps = [
  [Film, "Assign your videos", "Add a player for each screen in the Mac app. Choose a clip for each one and the installer checks that the frame counts match."],
  [MemoryStick, "Prepare the cards", "Choose Wi-Fi or Ethernet, then write a microSD card for each player. The installer verifies every card before ejecting it."],
  [MonitorPlay, "Power on", "Connect each Raspberry Pi to its screen over HDMI and switch it on. The players find each other and loop their clips on a shared timeline."],
] as const

const questions = [
  ["Can each screen show a different video?", "Yes. Each player reads its own file. You can split a panorama into separate clips before importing them, or show entirely different scenes of the same length."],
  ["Does my Mac have to stay connected?", "No. Once the cards are ready, the Raspberry Pis handle playback. They exchange timing information over the local network. The videos stay on the cards."],
  ["Can I run a single screen offline?", "Yes. Add one player and the installer skips network setup. The Pi starts looping its video as soon as it boots."],
  ["What happens after a power cut?", "Playback starts automatically when power returns. If one player restarts while the others keep running, it seeks to the current position when it rejoins."],
  ["How closely do the screens match?", "In two five-minute tests at 30 fps, the largest measured gap between players delivering decoded frames was 5.87 ms. The timing of the images on physical displays still needs verification."],
]

function Preview() {
  return <figure aria-label="Illustration of three players showing a continuous forest panorama at the same timecode">
    {[0, 1, 2].map(i => <div key={i} aria-hidden="true">
      <div className="display">
        <img src="forest-2160.webp" srcSet="forest-1088.webp 1088w, forest-2160.webp 2160w"
          sizes="(max-width: 1200px) 94vw, 1160px" width="2160" height="405" alt=""
          fetchPriority="high" style={{ left: `-${i * 100}%` }} />
        <span><i />00:01:24:12</span>
      </div>
    </div>)}
  </figure>
}

function Home() {
  return <>
    <div className="hero">
      <h1>Multiple screens.<br /><em>One timeline.</em></h1>
      <p>Sync up to 16 screens for free from your Mac.<br className="hidden sm:block" /> Loop a 1080p H.264 MP4 on each Raspberry Pi Zero 2 W.</p>
      <div className="flex justify-center gap-3">
        <Button asChild><a href="setup.html">Get started <ArrowRight /></a></Button>
        <Button asChild variant="outline"><a href="#how">How it works <ArrowDown /></a></Button>
      </div>
    </div>
    <Preview />
    <section id="how">
      <h2>How it works</h2>
      <div className="grid gap-9 md:grid-cols-3">
        {steps.map(([Icon, title, copy]) => <div key={title}>
          <Icon className="text-primary mb-4" size={28} strokeWidth={1.6} />
          <h3>{title}</h3><p>{copy}</p>
        </div>)}
      </div>
    </section>
    <HardwareCosts />
    <section id="requirements" className="split">
      <h2>Requirements</h2>
      <dl>
        <dt>Free software for up to 16 screens</dt><dd>No subscription or per-screen fee. If you already have the hardware, you can get started for free.</dd>
        <dt>Setup</dt><dd>A Mac with Video Sync Installer and a microSD card reader.</dd>
        <dt>Per screen</dt><dd>A Raspberry Pi Zero 2 W or Pi 4 Model B, power supply, microSD card and matching HDMI cable.</dd>
        <dt>Network</dt><dd>For multiple players, choose private Wi-Fi without a router, an existing 2.4 GHz WPA2 Personal network or Ethernet. The Zero 2 W needs a USB adapter for Ethernet.</dd>
        <dt>Video</dt><dd>H.264 MP4 up to 1920 × 1080 at a constant 30 fps. Use 8-bit 4:2:0, disable B-frames and start with a keyframe at zero. Include a keyframe at least every 60 frames (2 seconds). All clips need the same frame count.</dd>
      </dl>
    </section>
    <CompareLinks />
    <section id="faq" className="split">
      <h2>FAQ</h2>
      <div>{questions.map(([q,a]) => <details key={q}>
        <summary>{q}<ChevronDown size={18} /></summary><p>{a}</p>
      </details>)}</div>
    </section>
  </>
}

function Guide() {
  return <article>
    <h1>Set up Video Sync</h1>
    <p>Start with a Mac, your clips and one Raspberry Pi per screen. Check the <a href="./#requirements">hardware and video requirements</a> before preparing your cards.</p>
    <h2>1. Open the installer</h2>
    <p>Launch Video Sync Installer on your Mac. If you’re building from source, install Rust, Xcode Command Line Tools and Docker, then run these commands from the project root. Build only the images for the boards you use.</p>
    <pre><code>{`make boot-image       # Zero 2 W
make boot-image-pi4   # Pi 4 Model B
./installer/bundle.sh
open 'installer/target/release/bundle/Video Sync Installer.app'`}</code></pre>
    <h2>2. Add players</h2>
    <p>In Players, name each screen, select its board and choose its video. For multiple players, choose Private Wi-Fi and enter the installation country code. One Pi hosts the network automatically. You can also use existing Wi-Fi or Ethernet if the network allows devices to communicate with each other.</p>
    <h2>3. Write the cards</h2>
    <p>In Output, choose Write SD cards. For local builds, open Advanced and select Use local images. Select <code>artifacts/boot-image/sdcard.img</code> for the Zero 2 W or <code>artifacts/boot-image/pi4/sdcard.img</code> for the Pi 4.</p>
    <p>Review the set and continue to SD cards. Writing erases the entire selected drive. Disconnect unrelated drives and check the disk identifier and capacity before confirming. Wait for verification and ejection, then label each card with its player name.</p>
    <h2>4. Start playback</h2>
    <p>Insert each card in its Pi. Connect HDMI and any Ethernet cables before powering on. Each player starts automatically. Keep the cards together as a set so the network names match.</p>
  </article>
}

export type Page = { file: string, title: string, description: string, item?: Comparison }

export function Site({ page, canonical }: { page: Page, canonical?: string }) {
  const { title, description, file, item } = page
  const home = file === "index.html"
  const software = {
    "@context": "https://schema.org",
    "@type": "SoftwareApplication",
    name: "Video Sync",
    description,
    url: canonical,
    applicationCategory: "MultimediaApplication",
    operatingSystem: ["macOS", "Linux"],
    offers: { "@type": "Offer", price: "0" },
  }
  return <html lang="en">
    <head>
      <meta charSet="utf-8" />
      <meta name="viewport" content="width=device-width, initial-scale=1" />
      <title>{title}</title>
      <meta name="description" content={description} />
      <meta property="og:title" content={title} />
      <meta property="og:description" content={description} />
      <meta property="og:type" content="website" />
      {canonical && <>
        <link rel="canonical" href={canonical} />
        <meta property="og:url" content={canonical} />
        <meta property="og:image" content={new URL("forest-2160.webp", canonical).href} />
      </>}
      {home && <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(software) }} />}
      <link rel="icon" href="icon.svg" />
      <link rel="stylesheet" href="styles.css" />
    </head>
    <body>
      <header>
        <a className="brand" href="./"><img src="icon.svg" alt="" width="36" height="36" />Video Sync</a>
        <nav><a className="hidden sm:block" href="./#how">How it works</a><a href="./#cost">Cost</a><a href="./#compare">Compare</a><a className="hidden sm:block" href="./#requirements">Requirements</a><a href="./#faq">FAQ</a></nav>
      </header>
      <main>{item ? <ComparisonPage item={item} /> : home ? <Home /> : <Guide />}</main>
      <footer><a href="./">Video Sync</a><a href={!home ? "./" : "setup.html"}>{!home ? "Home" : "Setup guide"} <ArrowRight size={15} /></a></footer>
    </body>
  </html>
}
