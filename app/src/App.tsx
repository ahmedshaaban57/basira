// The whole window: the list of cases on the left and the chosen case on the right.
// It listens to the Rust side and reads a report again when a scan step ends.
import { listen } from '@tauri-apps/api/event'
import { useCallback, useEffect, useRef, useState } from 'react'
import { api, type Case, type Config, type Details, type Example } from './api'
import { CaseList } from './CaseList'
import { FileView } from './FileView'
import { FolderView } from './FolderView'
import { InputPanel } from './InputPanel'
import { Settings } from './Settings'
import { Welcome } from './Welcome'
import { clean, levels, size } from './words'

function applyTheme(theme: Config['theme']) {
  if (theme === 'system') delete document.documentElement.dataset.theme
  else document.documentElement.dataset.theme = theme
}

export function App() {
  const [cases, setCases] = useState<Case[]>([])
  const [selected, setSelected] = useState<string | null>(null)
  const [details, setDetails] = useState<Details | null>(null)
  const [problems, setProblems] = useState<string[]>([])
  const [adding, setAdding] = useState(false)
  const [showSettings, setShowSettings] = useState(false)
  const [version, setVersion] = useState('')
  /** Two example versions that the Compare tab shows at once. */
  const [pair, setPair] = useState<string[]>([])
  const problem = useCallback((e: unknown) => setProblems((p) => [...p, String(e)]), [])

  const putCase = useCallback((changed: Case) => {
    setCases((all) => {
      const known = all.some((c) => c.id === changed.id)
      return known ? all.map((c) => (c.id === changed.id ? changed : c)) : [changed, ...all]
    })
  }, [])

  useEffect(() => {
    api.version().then(setVersion, problem)
    api.settings().then((s) => applyTheme(s.config.theme), problem)
    const stop = listen<Case>('case', (event) => putCase(event.payload))
    // After listening starts, so no change can fall between the two.
    stop.then(() => api.cases()).then(setCases, problem)
    return () => void stop.then((f) => f())
  }, [problem, putCase])

  const current = cases.find((c) => c.id === selected) ?? null
  const revision = current?.revision
  const latest = useRef<string | null>(null)
  latest.current = selected
  useEffect(() => {
    if (!selected || revision === undefined) return setDetails(null)
    api.details(selected).then(
      // Answers can arrive late, after another case was picked.
      (d) => latest.current === selected && setDetails(d),
      problem,
    )
  }, [selected, revision, problem])

  const add = useCallback(
    async (paths: string[]) => {
      if (!paths.length) return
      setAdding(true)
      setProblems([])
      try {
        const added = await api.add(paths)
        added.cases.forEach(putCase)
        setProblems(added.problems)
        if (added.cases[0]) {
          setSelected(added.cases[0].id)
          setShowSettings(false)
        }
        return added.cases.map((c) => c.id)
      } catch (e) {
        problem(e)
      } finally {
        setAdding(false)
      }
    },
    [problem, putCase],
  )

  const tryExample = async (which: Example) => {
    try {
      const ids = await add(await api.example(which))
      if (which === 'versions' && ids) setPair(ids)
    } catch (e) {
      problem(e)
    }
  }
  const goHome = () => {
    setSelected(null)
    setShowSettings(false)
  }
  const open = (c: Case) => {
    putCase(c)
    setSelected(c.id)
  }
  const rescan = (deep: boolean) => {
    if (current) api.rescan(current.id, deep).then(putCase, problem)
  }
  const remove = (c: Case) =>
    api.remove(c.id).then(() => {
      setCases((all) => all.filter((x) => x.id !== c.id))
      if (selected === c.id) setSelected(null)
    }, problem)

  return (
    <div className="app">
      <aside>
        <header>
          <h1>
            Basira <span lang="ar">بصيرة</span>
          </h1>
          <button onClick={() => setShowSettings(!showSettings)} aria-pressed={showSettings}>
            Settings
          </button>
        </header>
        <button className="main new" onClick={goHome}>
          Study something new
        </button>
        <CaseList
          cases={cases}
          selected={showSettings ? null : selected}
          onSelect={(id) => {
            setSelected(id)
            setShowSettings(false)
          }}
          onRemove={remove}
        />
        <footer className="quiet">Version {version}. Files are only read, never run.</footer>
      </aside>
      <main>
        {problems.length > 0 && (
          <div className="problems" role="alert">
            <ul>
              {problems.map((p, i) => (
                <li key={i}>{clean(p)}</li>
              ))}
            </ul>
            <button onClick={() => setProblems([])}>Close</button>
          </div>
        )}
        {showSettings ? (
          <Settings onTheme={applyTheme} />
        ) : (
          <>
            <InputPanel busy={adding} onAdd={add} onCase={open} onProblem={problem} />
            {current ? (
              <CaseView
                key={current.id}
                current={current}
                cases={cases}
                details={details?.case.id === current.id ? details : null}
                onRescan={rescan}
                compareWith={pair[0] === current.id ? pair[1] : undefined}
              />
            ) : (
              <Welcome busy={adding} onExample={tryExample} />
            )}
          </>
        )}
      </main>
    </div>
  )
}

function CaseView(props: {
  current: Case
  cases: Case[]
  details: Details | null
  onRescan: (deep: boolean) => void
  compareWith?: string
}) {
  const { current, cases, details, onRescan, compareWith } = props
  const busy = current.status === 'queued' || current.status === 'running'
  return (
    <>
      <section className="case-head">
        <div>
          <h2>{clean(current.name)}</h2>
          <p className="quiet">
            {[clean(current.description), current.size > 0 && size(current.size)].filter(Boolean).join(' · ')}
          </p>
          <p className="quiet path">{clean(current.source)}</p>
        </div>
        {current.level && (
          <div className={`verdict ${current.level}`}>
            <span>
              <strong>{current.score}</strong> of 100
            </span>
            <span className="meter" aria-hidden="true">
              <i style={{ width: `${Math.max(3, current.score ?? 0)}%` }} />
            </span>
            <strong className="name">{levels[current.level].name}</strong>
            <small>{levels[current.level].text}</small>
          </div>
        )}
      </section>
      <div className="actions">
        {busy ? (
          <p role="status" className="working">
            {current.step ?? 'Waiting for the scan before it'}
          </p>
        ) : (
          <>
            <button onClick={() => onRescan(false)}>Scan again</button>
            <button onClick={() => onRescan(true)}>Deep scan</button>
            <span className="quiet">
              {current.deep
                ? 'This was a deep scan.'
                : 'A deep scan also runs the slow tools. It can take many minutes.'}
            </span>
          </>
        )}
      </div>
      {current.origin?.checksum === 'mismatch' && (
        <p className="problems" role="alert">
          Warning: this file is not the one the site promised. Its checksum is different, so it may have been
          changed or damaged. Do not run it.
        </p>
      )}
      {current.origin?.checksum === 'match' && (
        <p className="quiet">The checksum matches, so the file arrived exactly as the site describes it.</p>
      )}
      {current.error && (
        <p className="problems" role="alert">
          {clean(current.error)}
        </p>
      )}
      {details?.report && (
        <FileView report={details.report} busy={busy} deep={current.deep} current={current} cases={cases} compareWith={compareWith} />
      )}
      {details?.folder && current.revision > 0 && (
        <FolderView report={details.folder} busy={busy} deep={current.deep} current={current} cases={cases} compareWith={compareWith} />
      )}
    </>
  )
}
