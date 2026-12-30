// The row of tabs, which also works with the keyboard, and small shared pieces.
import { useState, type KeyboardEvent, type ReactNode } from 'react'
import type { ToolReport } from './api'
import { clean, toolName, toolStatus } from './words'

export function Tabs(props: { tabs: { name: string; body: () => ReactNode }[]; start?: string }) {
  const first = Math.max(
    0,
    props.tabs.findIndex((t) => t.name === props.start),
  )
  const [active, setActive] = useState(first)
  // Tabs that were opened stay alive, so a slow answer isn't lost on the way.
  const [opened, setOpened] = useState<number[]>([first])
  const show = (i: number) => {
    setActive(i)
    setOpened((all) => (all.includes(i) ? all : [...all, i]))
  }
  const move = (e: KeyboardEvent) => {
    const step = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0
    if (!step) return
    const next = (active + step + props.tabs.length) % props.tabs.length
    show(next)
    document.getElementById(`tab-${next}`)?.focus()
  }
  return (
    <>
      <div role="tablist" className="tabs" onKeyDown={move}>
        {props.tabs.map((t, i) => (
          <button
            key={t.name}
            id={`tab-${i}`}
            role="tab"
            data-name={t.name}
            aria-selected={i === active}
            tabIndex={i === active ? 0 : -1}
            onClick={() => show(i)}
          >
            {t.name}
          </button>
        ))}
      </div>
      {props.tabs.map(
        (t, i) =>
          opened.includes(i) && (
            <div key={t.name} role="tabpanel" aria-labelledby={`tab-${i}`} className="panel" hidden={i !== active}>
              {t.body()}
            </div>
          ),
      )}
    </>
  )
}

/** What one outside tool answered, or a sentence on why there is no answer. */
export function Tool(props: {
  tool?: ToolReport
  name: string
  missing: string
  /** The children already show everything the message says. */
  listed?: boolean
  children?: ReactNode
}) {
  const { tool } = props
  return (
    <section>
      <h3>
        {props.name} {tool?.version && <small className="quiet">{clean(tool.version)}</small>}
      </h3>
      {!tool ? (
        <p className="quiet">{props.missing}</p>
      ) : (
        <>
          {!(props.listed && tool.status === 'ok') && (
            <p>
              {tool.status !== 'ok' && !tool.message.startsWith(toolStatus[tool.status]) && (
                <strong>{toolStatus[tool.status]}. </strong>
              )}
              {clean(tool.message)}
            </p>
          )}
          {tool.status === 'ok' && props.children}
        </>
      )}
    </section>
  )
}

/** REA's and Kuna's own answers, unchanged. */
export function RawTool(props: { tool?: ToolReport; id: string; missing: string }) {
  const [open, setOpen] = useState(false)
  const { tool } = props
  const shown = 200_000
  const text = open && tool?.data ? JSON.stringify(tool.data, null, 2) : ''
  return (
    <>
      <Tool tool={tool} name={toolName(props.id)} missing={props.missing} />
      {tool?.data && (
        <details onToggle={(e) => setOpen(e.currentTarget.open)}>
          <summary>Show the full answer</summary>
          <pre>{text.slice(0, shown)}</pre>
          {text.length > shown && (
            <p className="quiet">Only the beginning is shown here. The saved report has all of it.</p>
          )}
        </details>
      )}
    </>
  )
}
