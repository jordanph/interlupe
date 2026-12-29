import { HardwareCosts } from "./costs"
import { CompareLinks, ComparisonPage, type Comparison } from "./comparisons"
import React from "react"
import { Download, ArrowRight, ChevronDown, Film, MemoryStick, MonitorPlay } from "lucide-react"
import { Button } from "./components/ui/button"

const steps = [
  [Film, "Assign your videos", "Add a player for each screen in the Mac app. Choose a clip for each one and the installer checks that the frame counts match."],
  [MemoryStick, "Prepare the cards", "Choose Wi-Fi or Ethernet, then write a microSD card for each player. The installer verifies every card before ejecting it."],
  [MonitorPlay, "Power on", "Connect each Raspberry Pi to its screen over HDMI and switch it on. The players find each other and loop their clips on a shared timeline."],
] as const

const questions = [
  ["Can each screen show a different video?", "Yes. Each player reads its own file. You can split a panorama into separate clips before importing them, or show entirely different scenes of the same length."],
  ["Does my Mac have to stay connected?", "No. Once the cards are ready, the Raspberry Pis handle playback. They exchange timing information over the local network. The videos stay on the cards."],
  ["Can I run a single screen offline?", "Yes. Add one player and leave Dashboard networking and Developer Mode off to skip network setup. The Pi starts looping its video as soon as it boots."],
  ["Can I move Dashboard to another Mac?", "Yes. Export the installation from Dashboard and protect it with a password. Import the .vsync file on the other Mac and connect to the players’ network. Both Macs can control playback without rewriting the cards."],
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

function Home({ download }: { download: string }) {
  return <>
    <div className="hero">
      <h1>Multiple screens.<br /><em>One timeline.</em></h1>
      <p>Video Sync is free software for keeping up to 16 screens in sync.<br className="hidden sm:block" /> Bring one Raspberry Pi Zero 2 W per screen and install from your Mac.</p>
      <DownloadButton download={download} />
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
    <section className="management">
      <div>
        <h2>Run the show from your Mac</h2>
        <p>Open <a href="setup.html#dashboard">Dashboard</a> to check player health, pause every screen or jump to a point in the loop. The players keep looping when you close the app.</p>
        <p><a href="setup.html#updates">Send software updates</a> over the network while videos keep playing. Schedule the restart for after the show without removing any cards.</p>
      </div>
      <div>
        <Screenshot name="dashboard" alt="Dashboard with two example players and playback controls" />
        <p className="text-sm mt-2">Example installation with simulated player status</p>
      </div>
    </section>
    <HardwareCosts />
    <section id="requirements" className="split">
      <h2>Requirements</h2>
      <dl>
        <dt>Free software for up to 16 screens</dt><dd>No subscription or per-screen fee. If you already have the hardware, you can get started for free.</dd>
        <dt>Setup</dt><dd>A Mac with Video Sync Installer and a microSD card reader.</dd>
        <dt>Per screen</dt><dd>A Raspberry Pi Zero 2 W, micro USB power supply, microSD card and mini HDMI to HDMI cable.</dd>
        <dt>Network</dt><dd>For multiple players, choose private Wi-Fi without a router, an existing 2.4 GHz WPA2 Personal network or Ethernet. The Zero 2 W needs a USB adapter for Ethernet.</dd>
        <dt>Video</dt><dd>H.264 MP4 up to 1920 × 1080 at a constant 23.976, 24, 25, 29.97 or 30 fps. Use 8-bit 4:2:0, disable B-frames and start with a keyframe at zero. Include a keyframe at least every two seconds. All clips need the same frame rate and frame count.</dd>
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

function DownloadButton({ download }: { download: string }) {
  return <div className="download">
    <Button asChild><a href={download} download><Download />Download for Mac</a></Button>
    <small>Free preview for Apple silicon Macs · Not notarised by Apple</small>
  </div>
}

function Screenshot({ name, alt }: { name: string, alt: string }) {
  return <a className="screenshot" href={name + ".png"} aria-label={"Enlarge screenshot of " + alt}>
    <img src={name + ".png"} width="1070" height="800" loading="lazy" alt={alt} />
  </a>
}

function Guide({ download }: { download: string }) {
  return <article className="guide">
    <h1>Getting started</h1>
    <p>Use Video Sync Installer to prepare one microSD card for each Raspberry Pi Zero 2 W. Have your videos and a card reader handy. <a href="./#requirements">Check the requirements</a>.</p>
    <DownloadButton download={download} />
    <p>Unzip the download, move Video Sync Installer to Applications and open it. macOS may block this preview because Apple hasn’t notarised it.</p>
    <p className="text-sm">This example uses two screens. The screenshots show simulated cards, player status and updates. Select any screenshot to enlarge it.</p>

    <h2>1. Assign a video to each screen</h2>
    <p>In <strong>Players</strong>, use <strong>Add player</strong> or <strong>Remove last</strong> to match your screen count. Name each player and select <strong>Choose video…</strong> to add its H.264 MP4. Wait for the installer to check that the frame rates and frame counts match.</p>
    <p>For one screen, choose whether to connect it for Dashboard controls. Leave networking off for offline playback and skip to step 3.</p>
    <Screenshot name="players" alt="Players with two matching clips assigned to video-a and video-b" />

    <h2>2. Choose a network</h2>
    <p>For two or more screens, choose <strong>Private Wi-Fi</strong> and enter the two-letter country code where the players will run. One Pi hosts the network, so you don’t need a router.</p>
    <p>To reach the players from your usual network, choose <strong>Existing Wi-Fi</strong> for a shared 2.4 GHz WPA2 Personal network or <strong>Ethernet</strong> with a USB adapter on each Pi.</p>
    <Screenshot name="network" alt="Network with Private Wi-Fi selected and AU entered for Australia" />

    <h2>3. Choose how to prepare the cards</h2>
    <p>In <strong>Output</strong>, select <strong>Write SD cards</strong>. Connect your Mac to the internet for the first download. When the Raspberry Pi software shows <strong>Ready</strong>, select <strong>Continue</strong>.</p>
    <Screenshot name="output" alt="Output with Write SD cards selected and player software ready" />

    <h2>4. Review and name your installation</h2>
    <p>Check each video assignment and the network. For networked players, keep <strong>Save to Dashboard on this Mac</strong> selected and give the installation a name. The installer saves it after the whole set is complete. Select <strong>Continue to SD cards</strong>.</p>
    <Screenshot name="review" alt="Review with Forest Gallery named and Save to Dashboard selected" />

    <h2>5. Write one card at a time</h2>
    <p>Disconnect unrelated drives. Select the player, insert its card and choose <strong>Refresh</strong> if needed. <strong>Writing erases the entire selected disk.</strong> Check its identifier and capacity before selecting <strong>Erase and write…</strong> and approving the write.</p>
    <Screenshot name="write" alt="Write SD cards showing the selected player and the destination disk and capacity" />

    <h2>6. Start playback</h2>
    <p>Wait for verification and ejection, then label the card with the player name. Repeat for every player. Once all cards are verified, insert each into its Pi, connect HDMI and any Ethernet cables, then turn on the power. Playback starts automatically.</p>
    <Screenshot name="finish" alt="Write SD cards confirming both cards are verified and ejected" />

    <h2 id="dashboard">Control playback from Dashboard</h2>
    <p>Select <strong>Dashboard</strong> at the bottom left and open your saved installation. Connect your Mac to the players’ network. For Private Wi-Fi, use <strong>Join network</strong>. This may disconnect your Mac from its usual Wi-Fi.</p>
    <p>Check each player’s health or open <strong>Details</strong> for diagnostics. Pause, play, restart or mute the group. To jump to a point in the loop, enter minutes and seconds and select <strong>Seek</strong>. Keep the app open until all players confirm the change.</p>
    <Screenshot name="dashboard" alt="Dashboard showing two healthy players and group playback controls" />

    <h2 id="updates">Update players over the network</h2>
    <p>In Dashboard, select <strong>Check for updates</strong> while your Mac has internet access. With all compatible players connected, choose <strong>Stage player app</strong> or <strong>Stage system</strong> and confirm the transfer. Playback continues while the update copies to the players.</p>
    <p>Restart playback for an app update or reboot the players for a system update. To wait until after the show, enter a local time and choose <strong>Schedule…</strong>. Keep the app open and the Mac awake and connected until the update finishes.</p>
    <Screenshot name="updates" alt="A staged player app update with Restart playback and Schedule options" />
    <p>To replace a video, choose <strong>Edit or reflash…</strong> and prepare the affected card again. Network updates change player software only.</p>
  </article>
}

export type Page = { file: string, title: string, description: string, item?: Comparison }

export function Site({ page, canonical, download }: { page: Page, canonical?: string, download: string }) {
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
        <nav>
          <a href="setup.html" aria-current={file === "setup.html" ? "page" : undefined}>Getting started</a>
          <a className="hidden md:block" href="./#how">How it works</a>
          <a href="./#cost">Cost</a>
          <a className="hidden sm:block" href="./#compare">Compare</a>
          <a className="hidden lg:block" href="./#requirements">Requirements</a>
          <a className="hidden sm:block" href="./#faq">FAQ</a>
        </nav>
      </header>
      <main>{item ? <ComparisonPage item={item} /> : home ? <Home download={download} /> : <Guide download={download} />}</main>
      <footer><a href="./">Video Sync</a><a href={!home ? "./" : "setup.html"}>{!home ? "Home" : "Getting started"} <ArrowRight size={15} /></a></footer>
    </body>
  </html>
}
