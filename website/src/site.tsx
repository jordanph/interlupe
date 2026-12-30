import { FAQ } from "./faq"
import { Screenshot, DashboardGuide } from "./guide"
import { Features, Demonstrations } from "./features"
import { HelpPage, type Topic } from "./help"
import { HardwareCosts } from "./costs"
import { CompareLinks, ComparisonPage, type Comparison } from "./comparisons"
import React from "react"
import { Download, ArrowRight, ChevronDown, Film, MemoryStick, MonitorPlay } from "lucide-react"
import { Button } from "./components/ui/button"

const steps = [
  [Film, "Assign your videos", "Add a player for each screen in the Mac app. Choose a clip for each one and the installer checks that the frame counts match."],
  [MemoryStick, "Prepare the cards", "Choose a network for multiple screens. Write a microSD card for each player. The installer verifies every card before ejecting it."],
  [MonitorPlay, "Power on", "Connect each Raspberry Pi to its screen over HDMI and switch it on. Playback starts automatically."],
] as const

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
      <p>Loop a film or sync up to 16 screens in a gallery, museum or exhibition.<br className="hidden sm:block" /> Free Mac software and one Raspberry Pi Zero 2 W per screen.</p>
      <DownloadButton download={download} />
      <a className="more" href="#how">See how it works <ChevronDown size={16}/></a>
    </div>
    <Preview />
    <Features />
    <section id="how">
      <h2>How it works</h2>
      <div className="grid gap-9 md:grid-cols-3">
        {steps.map(([Icon, title, copy]) => <div key={title}>
          <Icon className="text-primary mb-4" size={28} strokeWidth={1.6} />
          <h3>{title}</h3><p>{copy}</p>
        </div>)}
      </div>
      <a className="more" href="setup.html">Follow the setup guide <ArrowRight size={16}/></a>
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
    <Demonstrations />
    <section id="requirements" className="split">
      <h2>Requirements</h2>
      <dl>
        <dt>Setup</dt><dd>An Apple silicon Mac, a microSD card reader and internet access for the first download.</dd>
        <dt>Per screen</dt><dd>One <a href="#cost">Pi Zero 2 W with accessories</a> and an HDMI display or projector.</dd>
        <dt>Network</dt><dd>Optional for one screen. For multiple screens, choose <a href="network.html">private Wi-Fi, existing Wi-Fi or Ethernet</a>.</dd>
        <dt>Video</dt><dd>Full HD H.264 MP4 up to 30 fps. The installer checks your files before writing the cards. <a href="video.html">See export settings</a>.</dd>
      </dl>
    </section>

    <section id="faq" className="split">
      <h2>FAQ</h2>
      <FAQ />
    </section>
    <CompareLinks />
    <section className="text-center">
      <h2>Ready to get started?</h2>
      <DownloadButton download={download} />
      <a className="more" href="setup.html">Read the setup guide <ArrowRight size={16}/></a>
    </section>
  </>
}

function DownloadButton({ download }: { download: string }) {
  return <div className="download">
    <Button asChild><a href={download} download><Download />Download for Mac</a></Button>
    <small>Free preview for Apple silicon Macs</small>
  </div>
}

function Guide({ download }: { download: string }) {
  return <article className="guide">
    <h1>Getting started</h1>
    <p>Use interlupe to prepare one microSD card for each Raspberry Pi Zero 2 W. Have your videos and a card reader handy. <a href="./#requirements">Check the requirements</a>.</p>
    <DownloadButton download={download} />
    <p>Open <strong>interlupe.dmg</strong> and drag interlupe onto the <strong>Applications</strong> folder. Once it finishes copying, eject the disk image and open interlupe from Applications.</p>
    <p className="text-sm">This example uses two screens. The screenshots show simulated cards, player status and updates. Select any screenshot to enlarge it.</p>

    <h2>1. Assign a video to each screen</h2>
    <p>In <strong>Players</strong>, use <strong>Add player</strong> or <strong>Remove last</strong> to match your screen count. Name each player and select <strong>Choose video…</strong> to add its <a href="video.html">H.264 MP4</a>. Wait for the installer to check that the frame rates and frame counts match.</p>
    <p>For one screen, choose whether to connect it for Dashboard controls. Leave networking off for offline playback and skip to step 3.</p>
    <Screenshot name="players" alt="Players with two matching clips assigned to video-a and video-b" />

    <h2>2. Choose a network</h2>
    <p>For one offline screen, leave Dashboard networking and Developer Mode off and skip to Output. <a href="network.html">Compare network options</a>.</p>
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

    <DashboardGuide />
  </article>
}

export type Page = { file: string, title: string, description: string, item?: Comparison, topic?: Topic }

export function Site({ page, canonical, download }: { page: Page, canonical?: string, download: string }) {
  const { title, description, file, item } = page
  const home = file === "index.html"
  const software = {
    "@context": "https://schema.org",
    "@type": "SoftwareApplication",
    name: "interlupe",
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
      <link rel="icon" href="icon.svg?loop" />
      <link rel="stylesheet" href="styles.css" />
    </head>
    <body>
      <header>
        <a className="brand" href="./"><img src="icon.svg?loop" alt="" width="36" height="36" />interlupe</a>
        <nav>
          <a href="./#features">Features</a>
          <a href="./#cost">Hardware &amp; cost</a>
          <a href="setup.html" aria-current={file === "setup.html" ? "page" : undefined}>Getting started</a>
          <a href="help.html" aria-current={page.topic === "help" ? "page" : undefined}>Help</a>
          <a className="nav-download" href={download} download>Download</a>
        </nav>
      </header>
      <main>{item ? <ComparisonPage item={item} /> : page.topic ? <HelpPage topic={page.topic} /> : home ? <Home download={download} /> : <Guide download={download} />}</main>
      <footer>
        <a href="./">interlupe</a>
        <a href="setup.html">Getting started</a>
        <a href="video.html">Video settings</a>
        <a href="help.html">Help</a>
        <a href="faq.html">FAQ</a>
        <a href="./#compare">Compare players</a>
      </footer>
    </body>
  </html>
}
