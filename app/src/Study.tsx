// The tabs for studying an app: Feature finder, Compare and Report.
import { open } from '@tauri-apps/plugin-dialog'
import { type FormEvent, type ReactNode, useEffect, useState } from 'react'
import {
  api,
  type Case,
  type Comparison,
  type Evidence,
  type FeatureList,
  type Hit,
  type LibraryPair,
  type Texts,
  type Study,
  type ToolReport,
} from './api'
import { Tool } from './Tabs'
import { useAsk } from './useAsk'
import { clean, cleanLines, clueKinds, count, levels, size, sureness } from './words'

export interface StudyProps {
  current: Case
  cases: Case[]
  /** Another case that Compare opens at once. */
  compareWith?: string
}

/** The three tabs, the same for files and folders. */
export const studyTabs = (props: StudyProps) => {
  const wait = props.current.status !== 'done'
  const tab = (name: string, body: ReactNode) => ({
    name,
    body: () => (wait ? <p className="empty">This opens when the scan is finished.</p> : body),
  })
  // A new revision starts them afresh, because old answers may no longer fit.
  const key = `${props.current.id} ${props.current.revision}`
  return [
    tab('Feature finder', <Features key={key} id={props.current.id} />),
    tab('Compare', <Compare key={key} {...props} />),
    tab('Report', <ReportTab key={key} current={props.current} />),
  ]
}

function Problem({ text }: { text: string }) {
  return text ? (
    <p className="problems" role="alert">
      {clean(text)}
    </p>
  ) : null
}

const evidence = (e: Evidence) => (
  <>
    <span className="quiet">{clueKinds[e.kind] ?? e.kind}:</span> <code>{clean(e.what)}</code>{' '}
    <span className="quiet path">in {clean(e.place)}</span>
  </>
)

interface Place {
  kind: string
  name: string | null
  place: string | null
  line: number | null
  /** Its name holds the words. The others are only connected to such a place. */
  direct: boolean
}

const placeList = (places: Place[]) => (
  <ul>
    {places.map((p, i) => (
      <li key={i}>
        <code>{clean(p.name ?? 'without a name')}</code>{' '}
        <span className="quiet">
          ({clean(p.kind)}){p.place && ` in ${clean(p.place)}`}
          {p.line !== null && `, line ${p.line}`}
        </span>
      </li>
    ))}
  </ul>
)

function Features({ id }: { id: string }) {
  const [study, setStudy] = useState<Study | null>(null)
  const [list, setList] = useState<FeatureList | null>(null)
  const [text, setText] = useState('')
  const [hits, setHits] = useState<Hit[] | null>(null)
  const [rea, setRea] = useState<{ name: string; answer: ToolReport } | null>(null)
  const [copied, setCopied] = useState('')
  const loading = useAsk()
  const searching = useAsk()
  const asking = useAsk()
  useEffect(() => {
    void loading.ask(Promise.all([api.study(id), api.features()]), ([s, l]) => {
      setStudy(s)
      setList(l)
    })
    // Only once: the parent starts this tab again for a new report.
  }, [id])

  const askRea = (what: string, name: string) => {
    setRea(null)
    void asking.ask(api.askRea(id, what), (answer) => setRea({ name, answer }))
  }
  const search = (e: FormEvent) => {
    e.preventDefault()
    setHits(null)
    void searching.ask(api.search(id, text), setHits)
  }
  const places: Place[] = rea?.answer.data?.places ?? []
  const connected = places.filter((p) => !p.direct)
  const missing = list?.features.filter((f) => !study?.features.some((x) => x.id === f.id)) ?? []
  return (
    <>
      <section>
        <h3>Search for anything</h3>
        <form className="row" onSubmit={search}>
          <input
            type="search"
            className="wide"
            aria-label="Search inside the app"
            placeholder="For example: update, tray, login"
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
          <button className="main" disabled={searching.busy || text.trim().length < 2}>
            Search
          </button>
          <button
            type="button"
            disabled={asking.busy || text.trim().length < 2}
            onClick={() => askRea(text.trim(), text.trim())}
          >
            Ask REA
          </button>
        </form>
        <p className="quiet">
          Search looks through names, libraries, functions and text. REA can say where something is in apps made
          of web code. Its first look at an app can take several minutes; after that it needs seconds.
        </p>
        {searching.busy && <p role="status">Searching...</p>}
        <Problem text={searching.error} />
        {hits && (
          <>
            <p>
              {hits.length ? count(hits.length, 'place') : 'Nothing was found. The app may use another word for it.'}
            </p>
            {hits.length > 0 && (
              <table className="hits">
                <tbody>
                  {hits.map((h, i) => (
                    <tr key={i}>
                      <td>{clueKinds[h.kind] ?? h.kind}</td>
                      <td className="code">{clean(h.text)}</td>
                      <td className="path quiet">{clean(h.place)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </>
        )}
      </section>
      {(asking.busy || asking.error || rea) && (
        <section>
          {asking.busy && (
            <p role="status" className="working">
              REA is reading the app. You can use the other tabs meanwhile.
            </p>
          )}
          <Problem text={asking.error} />
          {rea && (
            <Tool tool={rea.answer} name={`From REA: ${clean(rea.name)}`} missing="">
              {placeList(places.filter((p) => p.direct))}
              {connected.length > 0 && (
                <details>
                  <summary>{count(connected.length, 'more part')} of the code connected to them</summary>
                  {placeList(connected)}
                </details>
              )}
            </Tool>
          )}
        </section>
      )}
      <section>
        <h3>Features</h3>
        <p className="quiet">
          "Seen" means there is a direct clue. "Guessed" means only some text points to it, so check before you
          believe it.
        </p>
        {loading.busy && <p role="status">Reading the app. A large one can take a minute.</p>}
        <Problem text={loading.error} />
        {study?.features.map((f) => (
          <details key={f.id}>
            <summary>
              <strong>{clean(f.name)}</strong> <span className={`sure ${f.certainty}`}>{sureness[f.certainty]}</span>{' '}
              {clean(f.about)}
            </summary>
            <ul>
              {f.evidence.map((e, i) => (
                <li key={i}>{evidence(e)}</li>
              ))}
            </ul>
            <p>To build your own: {clean(f.build)}.</p>
            {f.check && <p>How to check yours: {clean(f.check)}</p>}
            <button disabled={asking.busy} onClick={() => askRea(f.id, f.name)}>
              Ask REA where it is
            </button>
          </details>
        ))}
        {study && !study.features.length && <p>Basira found no clue for any feature on its list.</p>}
        {study && missing.length > 0 && (
          <details>
            <summary>No clue for {count(missing.length, 'feature')} on the list. They can still be there.</summary>
            <p>{missing.map((f) => clean(f.name)).join(', ')}.</p>
          </details>
        )}
      </section>
      {list && (
        <section>
          <h3>The list of features</h3>
          <p>
            Basira knows {count(list.features.length, 'feature')}.{' '}
            {list.own
              ? `It uses your own list: ${clean(list.own)}`
              : 'You can add your own: make a copy of the list, then edit it in Notepad.'}
          </p>
          {!list.own && !copied && (
            <button
              onClick={() =>
                api.copyFeatures().then(
                  (path) => setCopied(`Saved as ${path}. Basira uses it from now on.`),
                  (e) => setCopied(String(e)),
                )
              }
            >
              Make my own copy
            </button>
          )}
          {copied && <p role="status">{clean(copied)}</p>}
        </section>
      )}
    </>
  )
}

/** Asks for a folder, then saves there. */
function Save(props: { label: string; save: (into: string) => Promise<string> }) {
  const { busy, error, ask } = useAsk()
  const [saved, setSaved] = useState('')
  const pick = async () => {
    const into = await open({ directory: true, title: 'Where should Basira save it?' })
    if (typeof into !== 'string') return ''
    return props.save(into)
  }
  return (
    <>
      <div className="row">
        <button
          className="main"
          disabled={busy}
          onClick={() => {
            setSaved('')
            void ask(pick(), setSaved)
          }}
        >
          {props.label}
        </button>
        <span role="status">{saved ? `Saved in ${clean(saved)}` : ''}</span>
      </div>
      <Problem text={error} />
    </>
  )
}

function Compare({ current, cases, compareWith }: StudyProps) {
  const others = cases.filter((c) => c.id !== current.id && c.status === 'done')
  const [other, setOther] = useState('')
  const [result, setResult] = useState<Comparison | null>(null)
  const [rea, setRea] = useState<ToolReport | null>(null)
  const { busy, error, ask } = useAsk()
  const asking = useAsk()
  const pick = (id: string) => {
    setOther(id)
    setResult(null)
    setRea(null)
    if (id) void ask(api.compare(current.id, id), setResult)
  }
  const ready = others.some((c) => c.id === compareWith)
  useEffect(() => {
    if (ready && compareWith) pick(compareWith)
    // Only when the suggested case becomes ready.
  }, [ready, compareWith])
  if (compareWith && !ready && cases.some((c) => c.id === compareWith && c.status !== 'failed')) {
    return <p className="empty">The second one is still being scanned. The comparison opens by itself.</p>
  }
  if (!others.length) {
    return <p className="empty">Add a second file or folder first. Then you can compare the two here.</p>
  }
  return (
    <>
      <section>
        <h3>Compare with another case</h3>
        <label>
          Compare {clean(current.name)} with{' '}
          <select value={other} disabled={busy} onChange={(e) => pick(e.target.value)}>
            <option value="">Pick a case</option>
            {others.map((c) => (
              <option key={c.id} value={c.id}>
                {clean(c.name)}
              </option>
            ))}
          </select>
        </label>
        {busy && <p role="status">Reading both. Large apps can take a minute.</p>}
        <Problem text={error} />
      </section>
      {result && (
        <>
          <SideBySide result={result} />
          <section>
            <h3>Keep it</h3>
            <p className="quiet">Saves compare.md for people and AI helpers, and compare.json for programs.</p>
            <Save label="Save the comparison" save={(into) => api.saveComparison(current.id, other, into)} />
          </section>
          <section>
            <h3>What REA says</h3>
            <p className="quiet">REA can compare the two in its own way. Large apps can take minutes.</p>
            <div className="row">
              <button
                disabled={asking.busy}
                onClick={() => void asking.ask(api.compareWithRea(current.id, other), setRea)}
              >
                Ask REA to compare
              </button>
              {asking.busy && <span role="status">REA is working...</span>}
            </div>
            <Problem text={asking.error} />
            {rea && (
              <>
                <p>{clean(rea.message)}</p>
                {rea.data && (
                  <details>
                    <summary>Show the full answer</summary>
                    <pre>{JSON.stringify(rea.data, null, 2).slice(0, 200_000)}</pre>
                  </details>
                )}
              </>
            )}
          </section>
        </>
      )}
    </>
  )
}

function SideBySide({ result }: { result: Comparison }) {
  const { a, b, stack, libraries, features } = result
  const rows: [string, string, string][] = [
    ['What it is', a.description, b.description],
    ['Size', size(a.size), size(b.size)],
    ['Files', a.files.toLocaleString('en'), b.files.toLocaleString('en')],
    ['Signing', a.signing, b.signing],
    ['Score', `${a.score}, ${levels[a.level].name}`, `${b.score}, ${levels[b.level].name}`],
  ]
  const head = (first: string) => (
    <thead>
      <tr>
        <th>{first}</th>
        <th>{clean(a.name)}</th>
        <th>{clean(b.name)}</th>
      </tr>
    </thead>
  )
  const names = (list: string[]) => (list.length ? list.map(clean).join(', ') : 'Nothing')
  return (
    <>
      <section>
        <h3>Side by side</h3>
        <table className="versus">
          {head('')}
          <tbody>
            {rows.map(([name, x, y]) => (
              <tr key={name}>
                <th scope="row">{name}</th>
                <td>{clean(x)}</td>
                <td>{clean(y)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
      <section>
        <h3>What they are built on</h3>
        <dl>
          <dt>Both</dt>
          <dd>{names(stack.both)}</dd>
          <dt>Only {clean(a.name)}</dt>
          <dd>{names(stack.only_a)}</dd>
          <dt>Only {clean(b.name)}</dt>
          <dd>{names(stack.only_b)}</dd>
        </dl>
      </section>
      <section>
        <h3>Features</h3>
        <p className="quiet">"No clue" doesn't prove that a feature is missing.</p>
        <table className="versus">
          {head('Feature')}
          <tbody>
            {features.map((f) => (
              <tr key={f.id}>
                <th scope="row">{clean(f.name)}</th>
                {[f.a, f.b].map((side, i) => (
                  <td key={i} className={side ? `sure ${side}` : 'quiet'}>
                    {side ? sureness[side] : 'No clue'}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </section>
      <section>
        <h3>Libraries</h3>
        <Pairs title="Both" list={libraries.both} />
        <Pairs title={`Only ${clean(a.name)}`} list={libraries.only_a} />
        <Pairs title={`Only ${clean(b.name)}`} list={libraries.only_b} />
      </section>
    </>
  )
}

function Pairs({ title, list }: { title: string; list: LibraryPair[] }) {
  const version = (p: LibraryPair) => {
    if (p.a && p.b && p.a !== p.b) return `${p.a} and ${p.b}`
    return p.a || p.b
  }
  return (
    <details>
      <summary>
        <strong>{title}</strong> ({list.length})
      </summary>
      <ul className="names">
        {list.slice(0, 500).map((p) => (
          <li key={p.name}>
            {clean(p.name)} {clean(version(p))}
          </li>
        ))}
      </ul>
    </details>
  )
}

function ReportTab({ current }: { current: Case }) {
  const [texts, setTexts] = useState<Texts | null>(null)
  const [purpose, setPurpose] = useState('')
  const [copied, setCopied] = useState('')
  const [app, setApp] = useState('')
  const [sent, setSent] = useState('')
  const { busy, error, ask } = useAsk()
  useEffect(() => {
    void ask(api.texts(current.id, ''), setTexts)
    // Only once: the parent starts this tab again for a new report.
  }, [current.id])
  return (
    <>
      <section>
        <h3>Save everything</h3>
        <p className="quiet">
          Pick a folder. Basira makes a new folder in it with report.md, blueprint.md and build-steps.md for people and
          AI helpers, and the same as .json for programs. The App Blueprint describes how the app is built and what is still
          unknown.
        </p>
        <Save label="Save report and blueprint" save={(into) => api.saveReport(current.id, purpose, into)} />
      </section>
      <section>
        <h3>Prompt for an AI</h3>
        <p className="quiet">
          It asks an AI helper to plan a new app of your own with open libraries, without copying this one.
        </p>
        <label className="stack">
          What is this app for? One sentence of your own helps the AI most.
          <input
            value={purpose}
            maxLength={300}
            placeholder="For example: it keeps my notes and links them"
            onChange={(e) => {
              setPurpose(e.target.value)
              setCopied('')
            }}
            onBlur={() => void ask(api.texts(current.id, purpose), setTexts)}
          />
        </label>
        {busy && <p role="status">Reading the app. A large one can take a minute.</p>}
        <Problem text={error} />
        {texts && (
          <>
            <div className="row">
              <button
                disabled={busy}
                onClick={() =>
                  navigator.clipboard.writeText(texts.prompt).then(
                    () => setCopied('Copied. Paste it into your AI helper.'),
                    () => setCopied('Windows did not allow copying. Select the text below instead.'),
                  )
                }
              >
                Copy the prompt
              </button>
              <span role="status">{copied}</span>
            </div>
            <p className="quiet">
              It is about {Math.ceil(texts.prompt.length / 4 / 100) * 100} tokens long. Tokens are the word pieces that
              an AI counts.
            </p>
            <details>
              <summary>Show the prompt</summary>
              <pre className="wrap">{cleanLines(texts.prompt)}</pre>
            </details>
          </>
        )}
      </section>
      {texts && <Steps steps={texts.steps} />}
      {texts && <Helper text={texts.helper} />}
      <section>
        <h3>Send to another app</h3>
        <p className="quiet">
          Puts the report and blueprint in Basira's own outbox, in a folder with that app's name. The app must be made
          to look there. The file you studied is not sent.
        </p>
        <form
          className="row"
          onSubmit={(e) => {
            e.preventDefault()
            api.sendToApp(current.id, app).then(
              (path) => setSent(`Saved as ${path}`),
              (e) => setSent(String(e)),
            )
          }}
        >
          <label>
            Name of the app{' '}
            <input value={app} maxLength={40} required placeholder="For example: My notes" onChange={(e) => setApp(e.target.value)} />
          </label>
          <button>Send</button>
          <span role="status">{clean(sent)}</span>
        </form>
      </section>
    </>
  )
}

/** The prompt as small messages. In a test, a small AI built far more this way. */
function Steps({ steps }: { steps: Texts['steps'] }) {
  const [last, setLast] = useState({ step: -1, failed: false })
  return (
    <section>
      <h3>Build it step by step</h3>
      <p className="quiet">
        Send these messages to one chat, one after another. Try what you get after each step, and go on only when it
        works. Skip the features you don't want.
      </p>
      <ol className="steps">
        {steps.map((step, i) => (
          <li key={i} className={i <= last.step ? 'done' : undefined}>
            <details>
              <summary>{clean(step.title)}</summary>
              <pre className="wrap">{cleanLines(step.text)}</pre>
            </details>
            <button
              aria-label={`Copy step ${i + 1}`}
              onClick={() =>
                navigator.clipboard.writeText(step.text).then(
                  () => setLast({ step: i, failed: false }),
                  () => setLast({ step: last.step, failed: true }),
                )
              }
            >
              {i === last.step ? 'Copied' : 'Copy'}
            </button>
          </li>
        ))}
      </ol>
      <p role="status">
        {last.failed && 'Windows did not allow copying. Open the step and select its text instead.'}
      </p>
    </section>
  )
}

function Helper({ text }: { text: string }) {
  const [on, setOn] = useState<{ to: string } | null>(null)
  const [message, setMessage] = useState(text)
  const [answer, setAnswer] = useState('')
  const { busy, error, ask } = useAsk()
  useEffect(() => {
    api.settings().then(
      ({ config: { helper } }) =>
        setOn(helper.enabled ? { to: helper.url || `${helper.model}, through Ollama at ${helper.ollama_url}` } : null),
      () => {},
    )
  }, [])
  return (
    <section>
      <h3>Ask your own AI</h3>
      {!on ? (
        <p className="quiet">This is switched off. You can switch it on in Settings.</p>
      ) : (
        <>
          <label className="stack">
            Exactly this text is sent to {clean(on.to)}. You can change it first.
            <textarea rows={10} maxLength={4000} value={message} onChange={(e) => setMessage(e.target.value)} />
          </label>
          <div className="row">
            <button
              className="main"
              disabled={busy || !message.trim()}
              onClick={() => {
                setAnswer('')
                void ask(api.askHelper(message), setAnswer)
              }}
            >
              Ask
            </button>
            {busy && <span role="status">Thinking. A model on this computer can take minutes.</span>}
          </div>
          <Problem text={error} />
          {answer && (
            <>
              <pre className="wrap">{cleanLines(answer)}</pre>
              <p className="quiet">An AI wrote this answer, so it can be wrong. Basira's own tabs show the facts.</p>
            </>
          )}
        </>
      )}
    </section>
  )
}
