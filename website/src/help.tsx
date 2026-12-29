import React from "react"
import { DashboardGuide, Screenshot } from "./guide"

import { FAQ } from "./faq"

export const topics = [
  ["help", "Help", "Find setup instructions, video export settings, network options and playback help."],
  ["video", "Prepare your videos", "Export matching H.264 MP4 files for a single screen, a panorama or a group of players."],
  ["network", "Choose a network", "Set up offline playback, private Wi-Fi, venue Wi-Fi or wired Ethernet."],
  ["dashboard", "Dashboard", "Control playback, check player health, change clips and update software from your Mac."],
  ["troubleshooting", "Troubleshooting", "Resolve rejected videos, missing players, blank displays and card writing issues."],
  ["faq", "Frequently asked questions", "Learn about offline playback, power cuts, keeping screens in sync and moving Dashboard to another Mac."],
] as const
export type Topic = typeof topics[number][0]

function Video() {
  return <>
    <p>Prepare one file per screen. For a group, use the same frame rate and exact frame count throughout. A 20-second loop at 30 fps needs 600 frames in every file.</p>
    <h2>Export settings</h2>
    <p>Use H.264 in an MP4 container, up to 1920 × 1080, 8-bit 4:2:0. Disable B-frames. Start with a keyframe at time zero and add one at least every two seconds. Set a constant frame rate.</p>
    <table>
      <thead><tr><th scope="col" className="w-1/2">Frame rate</th><th scope="col">Maximum keyframe interval</th></tr></thead>
      <tbody>{[[23.976,47],[24,48],[25,50],[29.97,59],[30,60]].map(([fps,limit]) =>
        <tr key={fps}><th scope="row">{fps} fps</th><td>{limit} frames</td></tr>)}</tbody>
    </table>
    <p>For HDMI sound include one mono or stereo AAC or MP3 track. If only one screen should provide sound, export the other files without audio.</p>
    <h2 id="panorama">Split a panorama</h2>
    <p>For three side-by-side Full HD displays, start with a 5760 × 1080 canvas. Make three 1920 × 1080 timelines. Keep the original at 100% scale and crop the left, centre and right thirds, starting at horizontal pixels 0, 1920 and 3840. Use identical start and end frames and name each export after its position.</p>
    <h2>Start in your editor</h2>
    <p>Export a high-quality master for each screen. If your editor hides B-frame or keyframe settings, use one of the conversion methods below.</p>
    <p><strong>Premiere Pro</strong> — Select the sequence, open Export and choose the entire sequence or matching in and out points. Export a QuickTime ProRes 422 master.</p>
    <p><strong>DaVinci Resolve</strong> — On the Deliver page, choose Single Clip and render the same timeline range for each screen. On Mac, use QuickTime and ProRes 422.</p>
    <p><strong>Final Cut Pro</strong> — Select the project and choose Share → Export File. Choose Apple ProRes 422 and check the resolution and frame rate before saving.</p>
    <h2>Convert with HandBrake</h2>
    <p>Choose MP4 and H.264 (x264). Turn off automatic cropping, check the output size and select a supported frame rate with Constant Framerate. Enter <code>bframes=0:keyint=30</code> in the encoder’s extra options. Use a single AAC stereo track or remove audio.</p>
    <h2>Convert with FFmpeg</h2>
    <p><a href="video-sync.ffpreset" download>Download the FFmpeg preset</a> and save it beside a 30 fps master named master.mov. In Terminal, from that folder, run this command with an FFmpeg build that includes libx264.</p>
    <pre><code>ffmpeg -n -i master.mov -map 0:v:0 -map '0:a:0?' -vf fps=30 -c:v libx264 -pix_fmt yuv420p -fpre video-sync.ffpreset -c:a aac -ac 2 screen.mp4</code></pre>
    <p>For a different rate replace <code>fps=30</code> with your rate, using <code>24000/1001</code> for 23.976 or <code>30000/1001</code> for 29.97. This preserves the master’s dimensions. Use <code>-an</code> instead of the audio mapping and audio options for silent output.</p>
    <p><a href="setup.html">Load the exports into the installer</a> to check them together before writing any cards.</p>
  </>
}

function Network() {
  return <>
    <p><strong>One offline screen</strong> — Leave Dashboard networking and Developer Mode off. The player reads its card and loops independently.</p>
    <p><strong>Private Wi-Fi</strong> — For multiple players without a router, choose Private Wi-Fi and enter the country code for the installation. One Pi hosts the network. Keep all players within wireless range and test them in their final positions.</p>
    <Screenshot name="network" alt="Private Wi-Fi with the Australian country code" />
    <p><strong>Existing Wi-Fi</strong> — Use a 2.4 GHz WPA2 Personal network that lets devices communicate with each other. Enter the network name and password. Only test credentials near that network. Testing may disconnect your Mac from its current Wi-Fi.</p>
    <p><strong>Ethernet</strong> — Connect a compatible USB Ethernet adapter to the data port of each Zero 2 W. Connect the adapters to the same local network before powering up. You won’t need Wi-Fi credentials.</p>
    <p>For remote control, save the installation to <a href="dashboard.html">Dashboard</a> and join the players’ network from your Mac. <a href="setup.html">Continue setup</a>.</p>
  </>
}

function Troubleshooting() {
  return <>
    <h2>The installer rejects a clip</h2>
    <p>Check the reported frame number and <a href="video.html">export settings</a>. If one clip has an extra frame, check the end point on its timeline. Re-export from the same range as the others.</p>
    <h2>The card doesn’t appear</h2>
    <p>Reconnect the reader and choose Refresh. Check that macOS sees the card in Disk Utility. Disconnect unrelated drives and verify the capacity and identifier before writing. Writing erases the selected disk.</p>
    <h2>The screen stays blank</h2>
    <p>Check the display’s selected HDMI input, cable and power supply. Confirm the verified card belongs to this player. Connect HDMI before powering up. Test the cable and display with a known working source.</p>
    <h2>Dashboard can’t find a player</h2>
    <p>Confirm the Mac is on the <a href="network.html">players’ network</a>. For Private Wi-Fi, use Join network. On venue Wi-Fi, ask whether device isolation blocks connections. Check the player’s power and open Details for diagnostics.</p>
    <h2>Controls are waiting for players</h2>
    <p>Keep Dashboard open and restore any missing player’s connection. Group changes wait for all players to confirm. If the pictures look offset, check for different motion smoothing or processing settings on the displays.</p>
  </>
}

export function HelpPage({ topic }: { topic: Topic }) {
  return <article className="guide">
    {topic !== "help" && <a className="inline-block mb-6" href="help.html">← All help topics</a>}
    <h1>{topics.find(([key]) => key === topic)?.[1]}</h1>
    {topic === "help" && <>
      <h2><a href="setup.html">Getting started</a></h2>
      <p>Follow the illustrated guide from the first download to the first loop.</p>
      {topics.slice(1).map(([key,title,copy]) => <div key={key}><h2><a href={key + ".html"}>{title}</a></h2><p>{copy}</p></div>)}

    </>}
    {topic === "faq" && <div className="mt-10"><FAQ /></div>}
    {topic === "video" && <Video />}
    {topic === "network" && <Network />}
    {topic === "dashboard" && <><p>These screenshots show simulated players and updates.</p><DashboardGuide /></>}
    {topic === "troubleshooting" && <Troubleshooting />}
  </article>
}
