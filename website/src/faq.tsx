import React from "react"
import { ChevronDown } from "lucide-react"

const questions = [
  ["Is all of interlupe free?", "Yes. The Mac app, Dashboard and Raspberry Pi player are free to download and use. There’s no subscription or per-screen fee. You supply the hardware, including one Raspberry Pi Zero 2 W per screen."],
  ["How many screens can I use?", "Add one Raspberry Pi per screen. There’s no fixed screen limit on an existing Wi-Fi or Ethernet network. Capacity depends on your network, so test the full setup before opening."],
  ["Can each screen show a different video?", "Yes. Each player reads its own file. You can split a panorama into separate clips before importing them, or show entirely different scenes of the same length."],
  ["Does my Mac have to stay connected?", "No. Once the cards are ready, the Raspberry Pis handle playback. They exchange timing information over the local network. The videos stay on the cards."],
  ["Can I run a single screen offline?", "Yes. Add one player and leave Dashboard networking and Developer Mode off to skip network setup. The Pi starts looping its video as soon as it boots."],
  ["Can I move Dashboard to another Mac?", "Yes. Export the installation from Dashboard and protect it with a password. Import the .vsync file on the other Mac and connect to the players’ network. Both Macs can control playback without rewriting the cards."],
  ["What happens after a power cut?", "Playback starts automatically when power returns. If one player restarts while the others keep running, it seeks to the current position when it rejoins."],
  ["How closely do the screens match?", "In two five-minute tests at 30 fps, the largest measured gap between players delivering decoded frames was 5.87 ms. The timing of the images on physical displays still needs verification."],
]

export function FAQ() {
  return <div>{questions.map(([q,a]) => <details key={q}>
        <summary>{q}<ChevronDown size={18} /></summary><p>{a}</p>
      </details>)}</div>
}
