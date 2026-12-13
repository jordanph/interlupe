import { LupaCosts } from "./costs"
import React from "react"
import { ArrowRight } from "lucide-react"

export const comparisons = [
  {
    slug: "lupa",
    note: <LupaCosts />,
    name: "Lūpa",
    title: "Lūpa alternative for Raspberry Pi | Video Sync vs Lūpa",
    description: "Compare Lūpa’s USB media players with free Video Sync software for Raspberry Pi. Compare Australian prices for one, two or four screens.",
    summary: "USB media players or Raspberry Pis with microSD cards?",
    intro: "Lūpa is a dedicated media player. You bring a USB drive with your video and choose a port for looping or synchronized playback. Video Sync is free software for a Raspberry Pi you supply. You prepare the video and player together on a microSD card.",
    rows: [
      ["Per screen", "A Lūpa player and a USB drive", "A Raspberry Pi and a microSD card"],
      ["Sync connection", "Network cables to a switch or router", "2.4 GHz Wi-Fi or Ethernet"],
      ["Video output", "HDMI or analogue", "HDMI"],
      ["Change a clip", "Replace the video on the USB drive", "Prepare an updated card on your Mac"],
    ],
    heading: "What would a three-projector installation need?",
    example: "With Lūpa, connect three players to a switch or router and put each USB drive in its player’s SYNC port. With Video Sync, assign the three clips in one batch on your Mac. Write three cards, put one in each Pi and connect the projectors. If the gallery has suitable Wi-Fi, you can skip the network cables.",
    choice: "Choose Lūpa if staff need to swap USB drives between exhibitions or if you use analogue displays. Video Sync suits a fixed HDMI installation where you can prepare the cards in advance and reuse your own Raspberry Pis.",
    source: "https://lupaplayer.com/",
    reference: "Lūpa’s guide to Loop and Sync modes",
  },
  {
    slug: "mp4museum",
    name: "MP4Museum",
    title: "MP4Museum vs Video Sync | Raspberry Pi video synchronization",
    description: "Compare MP4Museum v6 and Video Sync for multi-screen installations. See which Raspberry Pi boards support sync and how to prepare two matching video loops.",
    summary: "How do you set up synchronized loops on two Raspberry Pis?",
    intro: "Both projects offer free software for looping videos in sync across Raspberry Pis. With MP4Museum v6, you assign one Pi to lead playback using a text file. With Video Sync, you prepare all the cards together on a Mac and the players choose a coordinator automatically.",
    rows: [
      ["Sync hardware", "Raspberry Pi 3 or older", "Raspberry Pi Zero 2 W or Pi 4 Model B"],
      ["Video files", "Name each clip sync.mp4 and match the durations", "Select clips by their original names and let the installer check frame counts"],
      ["Network", "Ethernet or Wi-Fi configured on the Pi", "Ethernet or Wi-Fi configured on the Mac"],
      ["Player roles", "Create sync-leader.txt on one player and sync-player.txt on the others", "Automatic coordinator selection"],
    ],
    heading: "Can you sync two Raspberry Pi 4 players?",
    example: "MP4Museum v6 can loop video on a Pi 4, but its sync mode requires a Pi 3 or older. Video Sync’s Mac installer lets you select two Pi 4 Model B boards, assign a different clip to each and write both cards. For a 20-second loop at 30 fps, each clip needs exactly 600 frames.",
    choice: "If you already have two Pi 3 boards, MP4Museum v6 lets you connect them directly with an Ethernet cable. Its guide recommends testing short loops carefully because the players can drift apart when the video restarts. Choose Video Sync if you want to check all your clips and configure the network in one pass on your Mac.",
    source: "https://mp4museum.org/howto-sync/",
    reference: "MP4Museum v6 sync setup and limitations",
    note: <p>This comparison covers <a href="https://mp4museum.org/download/">MP4Museum v6</a>. The <a href="https://mp4museum.org/v7-beta/">v7 beta</a> adds a browser interface for managing media on the Pi.</p>,
  },
  {
    slug: "brightsign",
    name: "BrightSign",
    title: "BrightSign vs Video Sync for synchronized video walls",
    description: "Choosing between BrightSign and a Raspberry Pi video wall? Compare interactive presentations, looping clips, hardware and how you prepare each screen.",
    summary: "Interactive video walls or a fixed loop across several screens?",
    intro: "BrightSign lets you combine synchronized video with interactive events in a presentation. Video Sync focuses on one repeating clip per screen. The software is free, whether you use one Raspberry Pi or a set of sixteen.",
    rows: [
      ["Players", "Compatible BrightSign hardware", "Raspberry Pi Zero 2 W or Pi 4 Model B"],
      ["Setup", "Author and publish a presentation", "Assign clips on a Mac and write the cards"],
      ["Playback", "Synchronized presentations, including interactive events", "Automatic looping on a shared timeline"],
      ["Video wall", "BrightWall in BrightAuthor Classic supports looping playlists", "Prepare one matching clip per display"],
    ],
    heading: "How do you split a film across a video wall?",
    example: "For a two-by-two wall with Video Sync, export the top left, top right, bottom left and bottom right as four separate videos. Give them identical frame counts and name each player after its position. The installer checks the clips before you write the cards. It doesn’t crop the original film for you.",
    choice: "For a museum exhibit where a visitor triggers the next scene, consider BrightSign’s Enhanced Sync. For a four-screen film that repeats all day, Video Sync lets you set up the loop once and take the Mac away.",
    source: "https://docs.brightsign.biz/technical/video-sync",
    reference: "BrightSign’s video synchronization documentation",
  },
  {
    slug: "adafruit-video-looper",
    name: "Adafruit Video Looper 2",
    title: "Adafruit Video Looper 2 vs Video Sync for Raspberry Pi",
    description: "Compare two free Raspberry Pi video players. Choose between USB playlists on a Pi 4 or 5 and synchronized microSD playback on a Zero 2 W or Pi 4.",
    summary: "A USB playlist on one Pi or synchronized clips on several?",
    intro: "Both projects offer free Raspberry Pi playback software. Adafruit’s Video Looper 2 uses VLC and plays files from a USB drive in alphabetical order by default. Video Sync prepares a card for each screen and keeps the players on a common timeline.",
    rows: [
      ["Boards", "Raspberry Pi 4 or 5", "Raspberry Pi Zero 2 W or Pi 4 Model B"],
      ["Media", "USB drive with optional copying to SD", "One H.264 MP4 on each microSD card"],
      ["Setup", "Install on Raspberry Pi OS and edit the configuration file", "Write ready-to-boot cards from macOS"],
      ["Control", "Optional GPIO buttons for playlist control", "Automatic startup and network synchronization"],
    ],
    heading: "Do you need a playlist or a shared timeline?",
    example: "For a foyer screen showing a series of short films, Adafruit’s default alphabetical playback lets you set the order by renaming the files. For two portraits that turn to face each other at the same moment, the position of each player in the film matters. Video Sync lets the two Pis share that position over the local network.",
    choice: "Choose Video Looper 2 for a USB playlist, a Pi 5 or physical playback buttons. Choose Video Sync for a Zero 2 W or when several screens need to repeat different clips together. A single Video Sync player can also loop offline.",
    source: "https://github.com/adafruit/pi_video_looper2",
    reference: "Adafruit’s Video Looper 2 installation and configuration guide",
  },
]

export type Comparison = typeof comparisons[number]

export function CompareLinks({ current }: { current?: Comparison }) {
  return <section id="compare" className="split">
    <h2>{current ? "More comparisons" : "Compare players"}</h2>
    <div>{comparisons.filter(item => item !== current).map(item =>
      <a className="comparison" key={item.slug} href={`video-sync-vs-${item.slug}.html`}>
        <div>Video Sync vs {item.name}<p>{item.summary}</p></div><ArrowRight size={18} />
      </a>
    )}</div>
  </section>
}

export function ComparisonPage({ item }: { item: Comparison }) {
  return <>
    <article>
      <h1>Video Sync vs {item.name}</h1>
      <p>{item.intro}</p>
      <table>
        <caption className="sr-only">Player features and setup</caption>
        <thead><tr><th scope="col">Feature</th><th scope="col">{item.name}</th><th scope="col">Video Sync</th></tr></thead>
        <tbody>{item.rows.map(([feature, theirs, ours]) =>
          <tr key={feature}><th scope="row">{feature}</th><td>{theirs}</td><td>{ours}</td></tr>
        )}</tbody>
      </table>
      <p className="text-sm">Source: <a href={item.source}>{item.reference}</a></p>
      {item.note}
      <h2>{item.heading}</h2><p>{item.example}</p>
      <h2>Which should you choose?</h2><p>{item.choice}</p>
      <h2>What does Video Sync cost?</h2>
      <p>The software is free with no per-screen fees. For each display, supply a Raspberry Pi, microSD card, HDMI cable and power. The <a href="./#cost">Zero 2 W parts list</a> covers 1080p H.264 MP4 playback at 30 fps. You’ll need a Mac and card reader for setup, plus a local network to sync multiple screens.</p>
      <p><a href="./#requirements">Check the requirements</a> or <a href="setup.html">set up your first player</a>.</p>
    </article>
    <CompareLinks current={item} />
  </>
}
