// The list of installed apps, to pick one without looking for its folder.
import { useEffect, useState } from 'react'
import { api, type InstalledApp } from './api'
import { clean } from './words'

/** Picks an installed app, so that nobody has to look for its folder. */
export function Installed(props: {
  busy: boolean
  onAdd: (paths: string[]) => void
  onProblem: (e: unknown) => void
}) {
  const { onProblem } = props
  const [apps, setApps] = useState<InstalledApp[] | null>(null)
  const [wanted, setWanted] = useState('')
  useEffect(() => {
    api.installed().then(setApps, onProblem)
  }, [onProblem])
  const words = wanted.toLowerCase().split(/\s+/)
  const shown = apps?.filter((a) => {
    const text = `${a.name} ${a.publisher ?? ''}`.toLowerCase()
    return words.every((w) => text.includes(w))
  })
  return (
    <div className="online">
      <input
        autoFocus
        className="wide"
        aria-label="Find an installed app"
        placeholder="Part of the app's name"
        value={wanted}
        onChange={(e) => setWanted(e.target.value)}
      />
      {!shown && <p role="status">Asking Windows...</p>}
      {shown?.length === 0 && (
        <p>Windows lists no such app. If it needs no setup, use Browse folders and pick its folder.</p>
      )}
      {shown && shown.length > 0 && (
        <ul className="installed" aria-label="Installed apps">
          {shown.map((a) => (
            <li key={a.folder}>
              <button disabled={props.busy} title={clean(a.folder)} onClick={() => props.onAdd([a.folder])}>
                <bdi>{clean(a.name)}</bdi>
                <span className="quiet"> {clean(a.version ?? '')}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
