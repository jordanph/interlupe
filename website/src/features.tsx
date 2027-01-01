import React from "react"
import { Monitor, Ruler, Volume2, Wifi, Zap } from "lucide-react"

export function Features() {
  return <section id="features">
    <div className="pair">
      <div>
        <img src="loop.webp" width="1080" height="720" alt="Gallery concept with ocean waves projected on a wall" />
        <h2>One screen.<br/><em>On repeat.</em></h2>
        <p>Connect a player to an HDMI screen or projector. Switch it on and the film starts. A single player can run entirely offline.</p>
      </div>
      <div>
        <img src="sync.webp" width="1080" height="720" alt="Gallery concept with orange ink spanning three panels" />
        <h2>Multiple screens.<br/><em>All in sync.</em></h2>
        <p>Show a different scene on each screen or <a href="video.html#panorama">split a panorama</a> into matching clips. The players stay in sync over Wi-Fi or Ethernet.</p>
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

export function Installation() {
  return <section>
    <div className="management">
      <div>
        <h2>Made for everyone.<br/><em>No coding needed.</em></h2>
        <p>New to Raspberry Pi? The Mac app guides you from choosing your videos to setting up each player.</p>
        <p>Once you’ve set up your players, leave your Mac at home. Your videos loop on their own and restart when power returns.</p>
      </div>
      <img className="w-full rounded-[14px] object-cover aspect-[16/9]" src="installation.jpg" width="1280" height="560" loading="lazy" alt="Raspberry Pi Zero 2 W mounted behind a monitor with power and HDMI cables connected" />
    </div>
    <div className="grid gap-9 md:grid-cols-3 mt-12">
      <div>
        <Ruler className="text-primary mb-4" size={28} strokeWidth={1.6} />
        <h3>Easy to mount</h3>
        <p>At just 65 × 30 mm, the Pi fits behind a screen or beside a projector. Use hook-and-loop strips to secure its case.</p>
      </div>
      <div>
        <Zap className="text-primary mb-4" size={28} strokeWidth={1.6} />
        <h3>Low power</h3>
        <p>Power the Pi directly from your screen or projector if its USB port supplies 5 V at 2 A. Otherwise, use a separate power adapter.</p>
      </div>
      <div>
        <Volume2 className="text-primary mb-4" size={28} strokeWidth={1.6} />
        <h3>Digital audio</h3>
        <p>One HDMI cable carries both video and digital stereo sound to your screen or projector.</p>
      </div>
    </div>
  </section>
}
