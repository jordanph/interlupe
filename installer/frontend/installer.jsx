import { useRef, useState } from "react"
import { ArrowLeft, ArrowRight, Check, CircleAlert, Download, MonitorPlay } from "lucide-react"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { cn } from "@/lib/utils"
import { FilesStep, NetworkStep, PlayersStep, ReviewStep, boards } from "./steps"

const steps = [
  { label: "Players", title: "Players and videos", description: "Assign a Raspberry Pi and an aligned H.264 MP4 to each player." },
  { label: "Network", title: "Network connection", description: "Choose how the players will connect to the same local network." },
  { label: "Image files", title: "Image files", description: "Choose a Buildroot base image for each Pi model and a folder for the exports." },
  { label: "Review", title: "Review setup", description: "Check the configuration before creating one SD card image per player." },
]

function newPlayer(id, index) {
  return { id, name: `video-${String.fromCharCode(97 + index)}`, board: "zero2w" }
}

const byteLength = (value) => new TextEncoder().encode(value).length

function validatePlayers(players) {
  if (players.some(({ name }) => !/^[a-z0-9](?:[a-z0-9-]{0,48}[a-z0-9])?$/.test(name))) {
    return "Use 1–50 lowercase letters, digits or internal hyphens for each player name."
  }
  if (new Set(players.map(({ name }) => name)).size !== players.length) {
    return "Give each player a unique name."
  }
  if (players.some(({ checking }) => checking)) return "Wait for video checks to finish."
  if (players.some(({ clip }) => !clip)) return "Choose a compatible video for each player."
  if (players.some(({ clip }) => clip.frames !== players[0].clip.frames)) {
    return "Frame counts differ. Choose videos with the same number of frames."
  }
}

function validateWifi(wifi) {
  if (byteLength(wifi.ssid) < 1 || byteLength(wifi.ssid) > 32) return "Enter a Wi-Fi network name of 1–32 bytes."
  if (!/^[a-z]{2}$/i.test(wifi.country.trim())) return "Enter a two-letter country code, such as AU."
  const length = byteLength(wifi.password)
  if ((length < 8 || length > 63) && !/^[a-f0-9]{64}$/i.test(wifi.password)) {
    return "Enter an 8–63 byte Wi-Fi password or a 64-digit hex key."
  }
}

export function Installer() {
  const [step, setStep] = useState(0)
  const [furthest, setFurthest] = useState(0)
  const [players, setPlayers] = useState(() => [newPlayer(0, 0), newPlayer(1, 1)])
  const [connection, setConnection] = useState("wifi")
  const [wifi, setWifi] = useState({ ssid: "", password: "", country: "", hidden: false })
  const [baseImages, setBaseImages] = useState({})
  const [destination, setDestination] = useState("")
  const [validationShown, setValidationShown] = useState(false)
  const [error, setError] = useState("")
  const [progress, setProgress] = useState("")
  const [result, setResult] = useState(null)
  const [exporting, setExporting] = useState(false)
  const heading = useRef(null)
  const content = useRef(null)
  const nextPlayerId = useRef(2)
  const dialogBusy = useRef(false)
  const exportBusy = useRef(false)
  const requiredBoards = Object.keys(boards).filter((board) => players.some((player) => player.board === board))
  const missingBase = requiredBoards.find((board) => !baseImages[board])
  const filesError = missingBase
    ? `Choose the ${boards[missingBase]} base image.`
    : !destination ? "Choose an export folder." : undefined
  const mode = players.length === 1 ? "offline" : connection
  const visibleSteps = mode === "offline" ? [0, 2, 3] : [0, 1, 2, 3]
  const position = visibleSteps.indexOf(step)
  const validation = [validatePlayers(players), mode === "wifi" ? validateWifi(wifi) : undefined, filesError]
  const firstInvalid = validation.findIndex(Boolean)
  const editLimit = result || firstInvalid === -1 ? 3 : firstInvalid
  const checking = players.some((player) => player.checking)
  const imageCount = `${players.length} ${players.length === 1 ? "image" : "images"}`

  function navigate(next) {
    if (next === step || exportBusy.current || dialogBusy.current) return
    setError("")
    setValidationShown(false)
    if (result) setResult(null)
    setStep(next)
    setFurthest(Math.max(furthest, next))
    if (content.current) content.current.scrollTop = 0
    requestAnimationFrame(() => heading.current?.focus({ preventScroll: true }))
  }

  function updateCount(count) {
    const next = players.slice(0, count)
    while (next.length < count) next.push(newPlayer(nextPlayerId.current++, next.length))
    setPlayers(next)
  }

  function updatePlayer(id, changes) {
    setPlayers((current) => current.map((player) => player.id === id ? { ...player, ...changes } : player))
  }

  async function pickPath(options) {
    if (dialogBusy.current) return
    dialogBusy.current = true
    setError("")
    try {
      return await window.__TAURI__.dialog.open(options)
    } catch (failure) {
      setError(String(failure))
    } finally {
      dialogBusy.current = false
    }
  }

  async function chooseVideo(player) {
    const path = await pickPath({
      title: `Choose a video for ${player.name}`,
      filters: [{ name: "MP4 video", extensions: ["mp4"] }],
    })
    if (!path) return
    updatePlayer(player.id, { video: path, clip: null, checking: true, error: "" })
    try {
      const clip = await window.__TAURI__.core.invoke("inspect_clip", { path })
      updatePlayer(player.id, { clip, checking: false })
    } catch (failure) {
      updatePlayer(player.id, { checking: false, error: String(failure) })
    }
  }

  async function chooseBase(board) {
    const path = await pickPath({
      title: `Select the ${boards[board]} base image`,
      filters: [{ name: "SD card image", extensions: ["img"] }],
    })
    if (path) setBaseImages((current) => ({ ...current, [board]: path }))
  }

  async function chooseDestination() {
    const path = await pickPath({ title: "Select an export folder", directory: true })
    if (path) setDestination(path)
  }

  async function submit(event) {
    event.preventDefault()
    if (exportBusy.current || dialogBusy.current || result) return
    if (step < 3) {
      if (validation[step]) setValidationShown(true)
      else navigate(visibleSteps[position + 1])
      return
    }
    if (firstInvalid !== -1) {
      navigate(firstInvalid)
      return
    }

    const request = {
      baseImages, destination,
      players: players.map(({ name, board, video }) => ({ name, board, video })),
      network: mode === "wifi" ? { mode, ...wifi } : { mode },
    }
    exportBusy.current = true
    setExporting(true)
    setError("")
    setProgress("Preparing export…")
    let unlisten
    try {
      unlisten = await window.__TAURI__.event.listen("export-progress", ({ payload }) => setProgress(payload))
      const output = await window.__TAURI__.core.invoke("export_images", { request })
      setWifi((current) => ({ ...current, password: "" }))
      setResult(output)
      if (content.current) content.current.scrollTop = 0
      requestAnimationFrame(() => heading.current?.focus({ preventScroll: true }))
    } catch (failure) {
      setError(String(failure))
    } finally {
      unlisten?.()
      exportBusy.current = false
      setExporting(false)
      setProgress("")
    }
  }

  const visibleError = error || (validationShown ? validation[step] : "")
  return (
    <div className="grid h-dvh grid-cols-[10.5rem_minmax(0,1fr)] sm:grid-cols-[12rem_minmax(0,1fr)] lg:grid-cols-[14rem_minmax(0,1fr)]">
      <aside className="overflow-y-auto border-r border-sidebar-border bg-sidebar px-4 py-7 text-sidebar-foreground lg:px-5">
        <div className="mb-8 flex items-center gap-2.5 px-2 text-sm font-semibold leading-tight">
          <span className="grid size-8 shrink-0 place-items-center rounded-md bg-sidebar-primary text-sidebar-primary-foreground">
            <MonitorPlay aria-hidden="true" className="size-4" />
          </span>
          Video Sync Installer
        </div>
        <nav aria-label="Setup steps">
          <ol className="relative space-y-1 before:absolute before:inset-y-5 before:left-5 before:w-px before:bg-sidebar-border">
            {visibleSteps.map((index, number) => (
              <li key={steps[index].label}>
                <Button
                  type="button"
                  variant="ghost"
                  aria-current={step === index ? "step" : undefined}
                  className={cn("relative h-11 w-full justify-start gap-2.5 px-2", step === index && "bg-sidebar-accent text-sidebar-accent-foreground")}
                  disabled={exporting || (index > Math.min(furthest, editLimit) && index !== step)}
                  onClick={() => navigate(index)}
                >
                  <span className={cn(
                    "grid size-6 shrink-0 place-items-center rounded-full border border-sidebar-border bg-sidebar text-xs",
                    step === index && "border-transparent bg-sidebar-primary text-sidebar-primary-foreground",
                  )} aria-hidden="true">
                    {index < step ? <Check className="size-3.5" /> : number + 1}
                  </span>
                  {steps[index].label}
                </Button>
              </li>
            ))}
          </ol>
        </nav>
      </aside>

      <main className="min-h-0 min-w-0">
        <form className="flex h-full flex-col" onSubmit={submit} noValidate>
          <div ref={content} className="flex-1 overflow-y-auto">
            <div className="mx-auto max-w-4xl px-6 py-8 lg:px-10 lg:py-10">
              <header className="mb-7">
                <h1 ref={heading} tabIndex={-1} className="text-3xl font-semibold tracking-tight outline-none">
                  {result ? "Images ready" : steps[step].title}
                </h1>
                {!result && <p className="mt-2 text-sm text-muted-foreground">{steps[step].description}</p>}
              </header>
              {step === 0 && <PlayersStep {...{ players, updateCount, updatePlayer, chooseVideo }} />}
              {step === 1 && <NetworkStep mode={mode} setConnection={setConnection} wifi={wifi} changeWifi={(changes) => setWifi((current) => ({ ...current, ...changes }))} />}
              {step === 2 && <FilesStep {...{ requiredBoards, baseImages, destination, chooseBase, chooseDestination }} />}
              {step === 3 && <ReviewStep {...{ players, mode, wifi, requiredBoards, baseImages, destination, result }} />}
            </div>
          </div>
          <footer className="shrink-0 border-t bg-background">
            <div className="mx-auto max-w-4xl space-y-3 px-6 py-4 lg:px-10">
              {visibleError && (
                <Alert variant="destructive" role="alert" className="max-h-24 overflow-auto">
                  <CircleAlert aria-hidden="true" />
                  <AlertDescription className="break-words">{visibleError}</AlertDescription>
                </Alert>
              )}
              <div className="flex min-h-9 items-center gap-2">
                {step > 0 && <Button type="button" variant="outline" disabled={exporting} onClick={() => navigate(visibleSteps[position - 1])}>
                  <ArrowLeft aria-hidden="true" /> Back
                </Button>}
                <p className="min-w-0 flex-1 text-sm text-muted-foreground" role="status">{progress}</p>
                {!result && <Button type="submit" disabled={exporting || (step === 0 && checking)}>
                  {step < 3 ? <>Continue <ArrowRight aria-hidden="true" /></>
                    : exporting ? <><Spinner aria-hidden="true" /> Creating images…</>
                      : <><Download aria-hidden="true" /> Create {imageCount}</>}
                </Button>}
              </div>
            </div>
          </footer>
        </form>
      </main>
    </div>
  )
}
