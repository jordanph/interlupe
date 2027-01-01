import React from "react"
import { Monitor, Wifi, Zap } from "lucide-react"

export function Features() {
  return <section id="features">
    <div className="pair">
      <div>
        <img src="loop.webp" width="1080" height="720" alt="Gallery concept with ocean waves projected on a wall" />
        <h2>One screen.<br/><em>One continuous loop.</em></h2>
        <p>Connect a player to an HDMI screen or projector. Switch it on and the film starts. A single player can run entirely offline.</p>
      </div>
      <div>
        <img src="sync.webp" width="1080" height="720" alt="Gallery concept with orange ink spanning three panels" />
        <h2>Up to 16 screens.<br/><em>One shared timeline.</em></h2>
        <p>Show a different scene on each screen or <a href="video.html#panorama">split a panorama</a> into matching clips. Each player reads its own file and keeps time with the others.</p>
      </div>
    </div>
    <p className="text-sm mt-5">Both gallery scenes are concept illustrations.</p>
  </section>
}

export function NetworkDiagram() {
  return <div className="diagram" role="img" aria-label="Two Raspberry Pis share timing over private Wi-Fi. Each connects to a separate HDMI screen and power supply.">
    {["A","B"].map((id,i) => <React.Fragment key={id}>
      {i === 1 && <div className="wireless"><Wifi/>Private Wi-Fi</div>}
      <div className="chain"><Monitor size={54} strokeWidth={1.2}/>HDMI<b>Player {id}</b><Zap size={18}/>Power</div>
    </React.Fragment>)}
  </div>
}

export function Demonstrations() {
  return <section>
    <h2>Inside an installation</h2>
    <div className="pair">
      <div>
        <img src="installation.jpg" width="1280" height="560" loading="lazy" alt="Raspberry Pi Zero 2 W mounted behind a monitor with power and HDMI cables connected" />
        <h3>Behind the screen</h3>
        <p>The Raspberry Pi Zero 2 W measures just 65 × 30 mm. Leave space for the mini HDMI and micro USB plugs, and keep the card slot accessible for changing films.</p>
      </div>
      <div>
        <div className="placeholder"><Monitor/>Two-screen video placeholder</div>
        <h3>Try a two-screen rehearsal</h3>
        <p>Use <a href="dashboard.html">Dashboard</a> to pause both players and seek to a distinctive frame. Resume playback, then watch both displays together as the clips loop.</p>
      </div>
    </div>
  </section>
}
