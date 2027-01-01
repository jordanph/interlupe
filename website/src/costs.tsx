import React from "react"
import { ChevronDown } from "lucide-react"
import { NetworkDiagram } from "./features"

const board = 28.50
const lupa = 329
const counts = [1, 2, 4]
const supplier = "https://core-electronics.com.au/raspberry-pi-zero-2-w-wireless"

// Foreign currency units per AUD, Reserve Bank of Australia.
const rateDate = "29 December 2026"
const currencies: [string, number, string][] = [
  ["AUD", 1, "AU"],
  ["CAD", 0.9350, "CA"],
  ["CHF", 0.5634, "CH LI"],
  ["CNY", 4.3448, "CN"],
  ["EUR", 0.6104, "AD AT BE BG CY DE EE ES FI FR GR HR IE IT LT LU LV MC ME MT NL PT SI SK SM VA XK"],
  ["GBP", 0.5093, "GB GG IM JE"],
  ["HKD", 5.1032, "HK"],
  ["IDR", 12034, "ID"],
  ["INR", 61.02, "IN"],
  ["JPY", 105.87, "JP"],
  ["KRW", 865.44, "KR"],
  ["MYR", 2.7108, "MY"],
  ["NZD", 1.2112, "NZ"],
  ["PGK", 2.9444, "PG"],
  ["PHP", 41.92, "PH"],
  ["SGD", 0.8468, "SG"],
  ["THB", 22.18, "TH"],
  ["TWD", 21.54, "TW"],
  ["USD", 0.6510, "US PR GU VI AS MP EC SV PA"],
  ["VND", 16897, "VN"],
]

function Price({ amount }: { amount: number }) {
  return <span data-aud={amount.toFixed(2)}>A${amount.toFixed(2)}</span>
}

function Currency() {
  return <>
    <label hidden id="currency-label" className="text-sm">Currency
      <select id="currency" className="ml-2 rounded-md border border-white/30 px-2 py-1">
        {currencies.map(([code, rate, regions]) =>
          <option key={code} value={code} data-rate={rate} data-regions={regions}>{code}</option>
        )}
      </select>
    </label>
    <script defer src="currency.js" />
  </>
}

function Rates() {
  return <>Estimates use <a href="https://www.rba.gov.au/statistics/frequency/exchange-rates.html">RBA exchange rates</a> from {rateDate}. Local prices may vary.</>
}

function EstimateNote() {
  return <p className="text-sm mt-5">Australian retail estimates on 30 December 2026 include GST and exclude delivery. <a href={supplier}>Core Electronics</a> lists a one-board limit per customer. Larger totals assume the same unit price elsewhere. <Rates /></p>
}

export function HardwareCosts() {
  return <section id="cost">
    <h2 className="mb-4">Hardware costs</h2>
    <p>interlupe is free. You’ll need one Raspberry Pi Zero 2 W per screen.</p>
    <div className="grid items-center gap-6 md:grid-cols-2 md:gap-12 my-9">
      <div>
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div>
            <p className="text-primary text-4xl font-semibold leading-tight"><Price amount={board} /></p>
            <p>Estimated per board, excluding accessories</p>
          </div>
          <Currency />
        </div>
        <table className="mt-4">
          <caption className="sr-only">Estimated cost of Raspberry Pi boards only</caption>
          <thead><tr><th scope="col">Screens</th><th scope="col">Board cost</th></tr></thead>
          <tbody>{counts.map(n => <tr key={n}><th scope="row">{n}</th><td><Price amount={board * n} /></td></tr>)}</tbody>
        </table>
      </div>
      <img className="justify-self-center max-w-full" src="player.svg" width="375" height="231" loading="lazy" alt="Pi Zero 2 W diagram. Insert the microSD on the left. Along the bottom are mini HDMI, USB data and micro USB power, from left to right." />
    </div>
    <details>
      <summary>What you’ll need <ChevronDown size={20} /></summary>
      <div id="requirements" className="management mt-6">
        <dl>
          <dt>For each screen</dt>
          <dd>One Raspberry Pi Zero 2 W, a microSD card, a mini HDMI to HDMI cable and an HDMI display or projector. Use a micro USB cable with a 5 V, 2 A USB port or a separate micro USB power supply.</dd>
          <dt>For setup</dt>
          <dd>An Apple silicon Mac, a microSD card reader and internet access for the first download.</dd>
          <dt>Video files</dt>
          <dd>Full HD H.264 MP4 up to 30 fps. <a href="video.html">See export settings</a>.</dd>
          <dt>No router required</dt>
          <dd>One screen works offline. Multiple players can create their own private Wi-Fi network or use <a href="network.html">existing Wi-Fi or Ethernet</a>.</dd>
        </dl>
        <NetworkDiagram />
      </div>
    </details>
    <details>
      <summary>How we estimate prices <ChevronDown size={20} /></summary>
      <EstimateNote />
    </details>
    <a className="inline-block mt-5" href="#compare">Compare with other players</a>
  </section>
}

export function LupaCosts() {
  return <>
    <h2 id="prices">What does the hardware cost?</h2>
    <p>The <a href="https://lupaplayer.com/pages/buy-lupa">Lūpa player</a> includes power, HDMI and Ethernet cables. You supply a USB drive. interlupe is free. Its column shows the <a href="./#cost">Raspberry Pi Zero 2 W board</a> alone, assuming you already have a microSD card, power supply and HDMI cable for each screen.</p>
    <div className="mt-5"><Currency /></div>
    <table className="mt-3">
      <caption className="sr-only">Estimated hardware prices</caption>
      <thead><tr><th scope="col">Screens</th><th scope="col">Lūpa player</th><th scope="col">Zero 2 W board only</th></tr></thead>
      <tbody>{counts.map(n =>
        <tr key={n}><th scope="row">{n}</th><td><Price amount={lupa * n} /></td><td><Price amount={board * n} /></td></tr>
      )}</tbody>
    </table>
    <EstimateNote />
  </>
}
