// The list of saved cases, with the colour of each score.
import { useState } from 'react'
import type { Case } from './api'
import { clean, levels } from './words'

function summary(c: Case) {
  if (c.status === 'queued') return 'Waiting'
  if (c.status === 'running') return c.step ?? 'Scanning'
  if (c.status === 'failed') return 'Not finished'
  if (!c.level) return c.kind === 'folder' ? 'No programs found' : 'Done'
  return `${levels[c.level].name}, ${c.score} of 100`
}

export function CaseList(props: {
  cases: Case[]
  selected: string | null
  onSelect: (id: string) => void
  onRemove: (c: Case) => void
}) {
  const [asking, setAsking] = useState<string | null>(null)
  if (!props.cases.length) return <p className="empty">Your cases will show up here.</p>
  return (
    <ul className="cases" aria-label="Cases">
      {props.cases.map((c) => (
        <li key={c.id} className={c.level && c.status !== 'failed' ? c.level : 'none'}>
          <button
            className="pick"
            aria-current={c.id === props.selected}
            onClick={() => props.onSelect(c.id)}
          >
            <span className="name">
              {clean(c.name)}
              {c.kind === 'folder' && <small> folder</small>}
            </span>
            <span className="quiet">{summary(c)}</span>
          </button>
          {asking === c.id ? (
            <span className="ask">
              Remove this case? Your original stays.
              <button
                onClick={() => {
                  setAsking(null)
                  props.onRemove(c)
                }}
              >
                Remove
              </button>
              <button onClick={() => setAsking(null)}>Keep</button>
            </span>
          ) : (
            c.status !== 'running' && (
              <button
                className="remove"
                aria-label={`Remove ${clean(c.name)}`}
                title="Remove this case"
                onClick={() => setAsking(c.id)}
              >
                ×
              </button>
            )
          )}
        </li>
      ))}
    </ul>
  )
}
