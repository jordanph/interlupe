import React from "react"

const board = 28.50
const lupa = 329
const supplier = "https://core-electronics.com.au/raspberry-pi-zero-2-w-wireless.html"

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
  return <span data-aud={amount}>A${amount.toFixed(2)}</span>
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

export function HardwareCosts() {
  return <section id="cost" className="split">
    <div>
      <h2 className="mb-5">Video Sync is free</h2>
      <p className="mb-6 max-w-xs">No subscription or per-screen fees. You supply the hardware.</p>
    </div>
    <div>
      <h3>Raspberry Pi Zero 2 W</h3>
      <div className="flex flex-wrap items-center gap-x-5 gap-y-2 mb-4">
        <span aria-live="polite" className="text-primary text-4xl font-semibold tracking-tight"><Price amount={board} /></span>
        <Currency />
      </div>
      <p>Buy one board per screen. You’ll also need a micro USB power supply, a microSD card and a mini HDMI to HDMI cable for each one.</p>
      <p className="text-sm mt-4">Board only, including GST, from <a href={supplier}>Core Electronics</a> on 13 December 2026. <Rates /></p>
      <a className="inline-block mt-5" href="video-sync-vs-lupa.html#prices">Compare costs for one, two or four screens</a>
    </div>
  </section>
}

export function LupaCosts() {
  return <>
    <h2 id="prices">What does the hardware cost?</h2>
    <p>Video Sync is free. The <a href="./#cost">Zero 2 W price</a> covers the board alone. Add a micro USB power supply, microSD card and mini HDMI to HDMI cable per screen. The <a href="https://lupaplayer.com/pages/buy-lupa">Lūpa player</a> includes power, HDMI and Ethernet cables. You supply a USB drive.</p>
    <div className="mt-5"><Currency /></div>
    <table className="mt-3">
      <caption className="sr-only">Estimated hardware prices</caption>
      <thead><tr><th scope="col">Screens</th><th scope="col">Lūpa player</th><th scope="col">Zero 2 W board only</th></tr></thead>
      <tbody>{[1, 2, 4].map(n =>
        <tr key={n}><th scope="row">{n}</th><td><Price amount={lupa * n} /></td><td><Price amount={board * n} /></td></tr>
      )}</tbody>
    </table>
    <p className="text-sm">Australian unit prices on 13 December 2026 include GST and exclude delivery. Check supplier limits for multiple boards. <Rates /></p>
  </>
}
