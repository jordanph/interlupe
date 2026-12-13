import React from "react"

const parts = [
  { name: "Raspberry Pi Zero 2 W", cents: 2850, slug: "raspberry-pi-zero-2-w-wireless" },
  { name: "16 GB microSD card", cents: 2011, slug: "sd-microsd-memory-card-16gb-class-10" },
  { name: "Mini HDMI to HDMI cable", cents: 1036, slug: "mini-hdmi-to-hdmi-cable" },
  { name: "12.5 W micro USB power supply", cents: 1379, slug: "official-raspberry-pi-12-5w-micro-usb-power-supply" },
]
const pi = parts.reduce((sum, part) => sum + part.cents, 0)
const lupa = 32900
const aud = (cents: number) => "A$" + (cents / 100).toFixed(2)
const checked = "13 December 2026"

export function HardwareCosts() {
  return <section id="cost" className="split">
    <div>
      <h2>1080p on a budget</h2>
      <p className="text-primary text-4xl font-semibold tracking-tight">{aud(pi)}</p>
      <p className="mb-6">Parts for one Wi-Fi player</p>
    </div>
    <div>
      <p>The <a href="https://www.raspberrypi.com/products/raspberry-pi-zero-2-w/">Raspberry Pi Zero 2 W</a> has built-in Wi-Fi and hardware decoding for H.264. With Video Sync, it can loop a 1080p MP4 at 30 fps on each screen. Reuse a suitable card, cable and power supply and you only need the {aud(parts[0].cents)} board.</p>
      <ul className="my-5">
        {parts.map(part => <li key={part.slug} className="flex justify-between gap-4 py-2">
          <a href={`https://core-electronics.com.au/${part.slug}.html`}>{part.name}</a>
          <span className="tabular-nums">{aud(part.cents)}</span>
        </li>)}
      </ul>
      <p className="text-sm">Core Electronics prices on {checked}, including GST. Shipping, displays, cases and setup equipment cost extra. The board and cable had lead times, with a limit of one board per customer.</p>
      <a className="inline-block mt-5" href="video-sync-vs-lupa.html#prices">Compare costs for one, two or four screens</a>
    </div>
  </section>
}

export function LupaCosts() {
  return <>
    <h2 id="prices">How much does each setup cost?</h2>
    <p>Compare the <a href="./#cost">Zero 2 W parts list</a> with a <a href="https://lupaplayer.com/pages/buy-lupa">ready-made Lūpa player</a>. Both include power and HDMI cables. The Pi total includes a microSD card. Lūpa includes an Ethernet cable and needs a separate USB drive for your video.</p>
    <table>
      <caption className="sr-only">Estimated hardware costs in Australian dollars</caption>
      <thead><tr><th scope="col">Screens</th><th scope="col">Lūpa</th><th scope="col">Video Sync on Zero 2 W</th></tr></thead>
      <tbody>{[1, 2, 4].map(n =>
        <tr key={n}><th scope="row">{n}</th><td>{aud(lupa * n)}</td><td>{aud(pi * n)}</td></tr>
      )}</tbody>
    </table>
    <p className="text-sm">Australian list prices including GST on {checked}. Estimates multiply single-unit prices and exclude delivery, displays, network equipment, setup time, a Mac and card reader, optional Pi cases and Lūpa USB drives. The Pi supplier limited boards to one per customer, so check availability before budgeting for multiple screens.</p>
  </>
}
