// One file: its tabs Overview, Made with, Structure, Strings, Rules and Code.
import { useDeferredValue, useEffect, useMemo, useState } from 'react'
import { api, type Config, type LookupService, type Report, type Section, type Structure } from './api'
import { type StudyProps, studyTabs } from './Study'
import { RawTool, Tabs, Tool } from './Tabs'
import {
  clean,
  count,
  entropyText,
  hex,
  importGroups,
  levels,
  lookups,
  PACKED,
  size,
  stringKinds,
  tactics,
  trust,
} from './words'

export function FileView(props: { report: Report; busy: boolean; deep: boolean } & StudyProps) {
  const { report } = props
  return (
    <Tabs
      start={props.compareWith ? 'Compare' : undefined}
      tabs={[
        { name: 'Overview', body: () => <Overview report={report} /> },
        { name: 'Made with', body: () => <MadeWith {...props} /> },
        { name: 'Structure', body: () => <StructureTab report={report} /> },
        { name: 'Strings', body: () => <Strings report={report} /> },
        { name: 'Rules & capabilities', body: () => <Rules {...props} /> },
        { name: 'Code', body: () => <Code {...props} /> },
        ...studyTabs(props),
      ]}
    />
  )
}

function Overview({ report }: { report: Report }) {
  const { score, hashes, file, structure } = report
  const signed = structure?.authenticode
  return (
    <>
      <section>
        <h3>Why this score</h3>
        <p>{levels[score.level].text}</p>
        <ul className="reasons">
          {score.reasons.map((r) => (
            <li key={r.id}>
              <span className="points">+{r.points}</span> {clean(r.text)}
            </li>
          ))}
        </ul>
        {!score.reasons.length && <p>Nothing added points.</p>}
      </section>
      {report.notes.length > 0 && (
        <section>
          <h3>Good to know</h3>
          <ul>
            {report.notes.map((n) => (
              <li key={n}>{clean(n)}</li>
            ))}
          </ul>
        </section>
      )}
      {(report.signature || (signed !== null && signed !== undefined)) && (
        <section>
          <h3>Signature</h3>
          <p>
            {report.signature
              ? `${trust[report.signature.trust]} ${report.signature.signer ? `Signed by: ${clean(report.signature.signer)}.` : ''}`
              : signed
              ? 'It carries a digital signature. Scan the file again to ask Windows whether it is valid.'
              : 'It carries no digital signature inside the file.'}
          </p>
        </section>
      )}
      {report.apk && (
        <section>
          <h3>Android app</h3>
          <p>
            {clean(report.apk.package ?? 'Unknown package')} {clean(report.apk.version_name ?? '')}, with{' '}
            {count(report.apk.activities.length, 'screen')} and{' '}
            {count(report.apk.services.length, 'background service')}.
          </p>
          <details>
            <summary>It asks for {count(report.apk.permissions.length, 'permission')}</summary>
            <List items={report.apk.permissions} />
          </details>
        </section>
      )}
      <section>
        <h3>Fingerprints</h3>
        <p className="quiet">
          The first three work like a serial number: search for them online to see what others know about
          this exact file. TLSH is different, because similar files get a similar one.
        </p>
        <dl>
          <dt>SHA-256</dt>
          <dd>{hashes.sha256}</dd>
          <dt>SHA-1</dt>
          <dd>{hashes.sha1}</dd>
          <dt>MD5</dt>
          <dd>{hashes.md5}</dd>
          <dt>TLSH</dt>
          <dd>{hashes.tlsh ?? 'The file is too small or too uniform for one.'}</dd>
        </dl>
        {file.truncated && (
          <p>
            The file is very large, so everything except these three fingerprints covers only its first{' '}
            {size(file.analyzed_bytes)}.
          </p>
        )}
      </section>
      <Lookups sha256={hashes.sha256} />
    </>
  )
}

function Lookups({ sha256 }: { sha256: string }) {
  const [network, setNetwork] = useState<Config['network'] | null>(null)
  const [answers, setAnswers] = useState<Partial<Record<LookupService, string>>>({})
  useEffect(() => {
    api.settings().then(
      (s) => setNetwork(s.config.network),
      () => {},
    )
  }, [])
  if (!network) return null
  const on = (Object.keys(lookups) as LookupService[]).filter((s) => network[s].enabled && network[s].key)
  const put = (service: LookupService, text: string) => setAnswers((all) => ({ ...all, [service]: text }))
  const ask = (service: LookupService) => {
    put(service, 'Asking...')
    api.lookUp(sha256, service).then(
      (a) => put(service, a.message),
      (e) => put(service, String(e)),
    )
  }
  return (
    <section>
      <h3>Ask others about this file</h3>
      {!on.length && (
        <p className="quiet">
          VirusTotal and MalwareBazaar are switched off. You can switch them on in Settings with your own key.
        </p>
      )}
      {on.map((service) => (
        <div key={service} className="row">
          <button onClick={() => ask(service)}>Ask {lookups[service].name}</button>
          <span className="quiet">Sent: SHA-256 only</span>
          <span role="status">{clean(answers[service] ?? '')}</span>
        </div>
      ))}
    </section>
  )
}

function MadeWith({ report, busy }: { report: Report; busy: boolean }) {
  const { identity, structure } = report
  const die = report.tools.find((t) => t.tool === 'die')
  const inside = report.tools.find((t) => t.tool === '7zip')
  const packed: string[] = inside?.data?.files ?? []
  const items: { kind: string; text: string; guess: boolean }[] = die?.data?.items ?? []
  const facts = [
    identity.is_electron && 'Electron: a website packed as a desktop app.',
    identity.is_dotnet && '.NET: usually written in C#. Such code is easy to read back.',
    identity.is_pyinstaller && 'PyInstaller: a Python program packed into one file.',
    identity.built_with?.length && `Built with ${identity.built_with.join(', ')}. It left its marks inside.`,
    identity.opened && `Packed with ${identity.opened}. Basira undid that and read what is inside.`,
    identity.locked &&
      `Locked with ${identity.locked}. The code only opens while the program runs, so Basira can't read it.`,
    identity.installer && `An installer made with ${identity.installer}. The real program is packed inside.`,
  ].filter((f): f is string => !!f)
  const info = Object.entries(structure?.version_info ?? {})
  return (
    <>
      <section>
        <h3>What Basira sees</h3>
        <p>{clean(identity.description)}</p>
        <ul>
          {facts.map((f) => (
            <li key={f}>{clean(f)}</li>
          ))}
        </ul>
      </section>
      <Tool
        tool={die}
        name="Detect It Easy"
        missing={busy ? 'Still working.' : 'It was not asked.'}
        listed={items.length > 0}
      >
        <table>
          <tbody>
            {items.map((i, n) => (
              <tr key={n}>
                <th scope="row">{clean(i.kind)}</th>
                <td>
                  {clean(i.text.replace(/^[^:]*: /, ''))}
                  {i.guess && <span className="quiet"> (a guess)</span>}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </Tool>
      {inside && (
        <Tool tool={inside} name="Packed inside this setup file" missing="">
          <details>
            <summary>Show {count(packed.length, 'file name')}</summary>
            <List items={packed} />
          </details>
        </Tool>
      )}
      {info.length > 0 && (
        <section>
          <h3>What it says about itself</h3>
          <p className="quiet">The author writes this text, so anyone can put any name here.</p>
          <dl>
            {info.map(([key, value]) => (
              <Pair key={key} name={key} value={value} />
            ))}
          </dl>
        </section>
      )}
    </>
  )
}

function Pair(props: { name: string; value: string }) {
  return (
    <>
      <dt>{clean(props.name)}</dt>
      <dd>{clean(props.value)}</dd>
    </>
  )
}

/** A closed list of names; long ones are cut so the screen stays quick. */
function List({ items }: { items: string[] }) {
  const most = 500
  return (
    <>
      <ul className="names">
        {items.slice(0, most).map((item, i) => (
          <li key={i}>{clean(item)}</li>
        ))}
      </ul>
      {items.length > most && <p className="quiet">And {items.length - most} more.</p>}
    </>
  )
}

function StructureTab({ report }: { report: Report }) {
  const s = report.structure
  if (!s) return <p className="empty">This kind of file has no program structure to show.</p>
  return (
    <>
      <section>
        <h3>Sections</h3>
        <p className="quiet">
          A program is split into parts called sections. The bar shows how random each part looks, from 0 to
          8. Past the line at {PACKED}, it is probably compressed or encrypted, which hides its contents.
        </p>
        <Entropy sections={s.sections} />
        <table>
          <thead>
            <tr>
              <th>Name</th>
              <th>Size</th>
              <th>May</th>
              <th>Meaning</th>
            </tr>
          </thead>
          <tbody>
            {s.sections.map((x, i) => (
              <tr key={i}>
                <td>{clean(x.name)}</td>
                <td>{size(x.file_size)}</td>
                <td>{permissions(x.permissions)}</td>
                <td>{entropyText(x.entropy)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
      <Imports structure={s} />
      <section>
        <h3>Details</h3>
        <dl>
          <Pair name="Starts at" value={hex((s.image_base ?? 0) + s.entry_point)} />
          <Pair name="Build time" value={s.timestamp_utc ? `${s.timestamp_utc} (can be faked)` : 'Not given'} />
          <Pair
            name="Resources"
            value={
              Object.entries(s.resources.by_type)
                .map(([type, n]) => `${n} ${type}`)
                .join(', ') || 'None'
            }
          />
          <Pair
            name="Extra data at the end"
            value={
              s.overlay
                ? `${size(s.overlay.size)}. ${entropyText(s.overlay.entropy)}. Installers keep their files here.`
                : 'None'
            }
          />
        </dl>
        {s.exports.total > 0 && (
          <details>
            <summary>It offers {count(s.exports.total, 'function')} to other programs</summary>
            <List items={s.exports.names} />
          </details>
        )}
        {s.warnings.map((w) => (
          <p key={w}>{clean(w)}</p>
        ))}
      </section>
    </>
  )
}

function permissions(p: string) {
  const words = [p.includes('r') && 'read', p.includes('w') && 'change', p.includes('x') && 'run']
  return words.filter(Boolean).join(', ') || 'nothing'
}

function Entropy({ sections }: { sections: Section[] }) {
  const row = 24
  const [left, width] = [90, 400]
  const height = sections.length * row
  const x = (value: number) => left + (value / 8) * width
  return (
    <svg
      viewBox={`0 0 ${left + width + 50} ${height + 20}`}
      className="chart"
      role="img"
      aria-label="How random each section looks, from 0 to 8"
    >
      {sections.map((s, i) => (
        <g key={i} transform={`translate(0 ${i * row})`}>
          <title>{`${clean(s.name)}: ${s.entropy.toFixed(2)}. ${entropyText(s.entropy)}.`}</title>
          <text x={left - 8} y={16} textAnchor="end">
            {clean(s.name).slice(0, 10)}
          </text>
          <rect x={left} y={4} width={width} height={16} className="track" />
          <rect
            x={left}
            y={4}
            width={x(s.entropy) - left}
            height={16}
            className={s.entropy > PACKED ? 'bar packed' : 'bar'}
          />
          <text x={left + width + 8} y={16}>
            {s.entropy.toFixed(2)}
          </text>
        </g>
      ))}
      <line x1={x(PACKED)} x2={x(PACKED)} y1={0} y2={height} className="limit" />
      <text x={x(PACKED)} y={height + 14} textAnchor="middle">
        {PACKED}
      </text>
    </svg>
  )
}

function Imports({ structure }: { structure: Structure }) {
  const { imports, libraries } = structure
  return (
    <section>
      <h3>Functions it borrows from Windows and other libraries</h3>
      <p>
        {count(imports.total, 'function')} from {count(libraries.length, 'library')}. Being able to do
        something doesn't mean that it does it.
      </p>
      {Object.entries(imports.groups).map(([group, names]) => (
        <details key={group}>
          <summary>
            <strong>{importGroups[group]?.name ?? group}</strong> ({names.length}).{' '}
            {importGroups[group]?.text}
          </summary>
          <List items={names} />
        </details>
      ))}
    </section>
  )
}

const PAGE = 300

function Strings({ report }: { report: Report }) {
  const { strings } = report
  const [kind, setKind] = useState('')
  const [search, setSearch] = useState('')
  const [limit, setLimit] = useState(PAGE)
  // Typing stays quick even with 20,000 strings.
  const wanted = useDeferredValue(search.trim().toLowerCase())
  const found = useMemo(
    () =>
      strings.items.filter(
        (s) => (!kind || s.kind === kind) && (!wanted || s.text.toLowerCase().includes(wanted)),
      ),
    [strings, kind, wanted],
  )
  return (
    <section>
      <h3>Readable text inside the file</h3>
      <p className="quiet">
        {kind ? stringKinds[kind]?.text : 'Text often shows what a program does. The most interesting comes first.'}
        {strings.capped && ` Basira kept ${strings.items.length.toLocaleString('en')} of ${strings.found.toLocaleString('en')}.`}
      </p>
      <div className="row">
        <input
          type="search"
          placeholder="Search"
          aria-label="Search the text"
          value={search}
          onChange={(e) => {
            setSearch(e.target.value)
            setLimit(PAGE)
          }}
        />
        <select
          aria-label="Kind of text"
          value={kind}
          onChange={(e) => {
            setKind(e.target.value)
            setLimit(PAGE)
          }}
        >
          <option value="">All kinds</option>
          {Object.entries(stringKinds)
            .filter(([k]) => strings.counts[k])
            .map(([k, v]) => (
              <option key={k} value={k}>
                {v.name} ({strings.counts[k]})
              </option>
            ))}
        </select>
        <span className="quiet">{count(found.length, 'result')}</span>
      </div>
      <table className="strings">
        <thead>
          <tr>
            <th>Where</th>
            <th>Kind</th>
            <th>Text</th>
          </tr>
        </thead>
        <tbody>
          {found.slice(0, limit).map((s, i) => (
            <tr key={i}>
              <td className="quiet">{hex(s.offset)}</td>
              <td>{stringKinds[s.kind]?.name ?? s.kind}</td>
              <td className="code">{clean(s.text)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {found.length > limit && <button onClick={() => setLimit(limit + PAGE)}>Show more</button>}
    </section>
  )
}

interface Capability {
  name: string
  attack?: { id: string; group: string; name: string }[]
}

function Rules({ report, busy }: { report: Report; busy: boolean }) {
  const { yara } = report
  const capa = report.tools.find((t) => t.tool === 'capa')
  const capabilities: Capability[] = capa?.data?.capabilities ?? []
  const groups = new Map<string, { name: string; technique: string }[]>()
  const put = (group: string, name: string, technique: string) =>
    groups.set(group, [...(groups.get(group) ?? []), { name, technique }])
  for (const c of capabilities) {
    for (const a of c.attack ?? []) put(a.group, c.name, `${a.id} ${a.name}`)
    if (!c.attack?.length) put('', c.name, '')
  }
  // capa-rs lists techniques for the whole file instead.
  for (const a of capa?.data?.attack ?? []) put(a.group, a.name, '')
  const order = [...groups].sort(([a], [b]) => Number(!a) - Number(!b) || a.localeCompare(b))
  return (
    <>
      <section>
        <h3>YARA rules</h3>
        <p className="quiet">YARA rules are patterns that experts write to recognise known files.</p>
        <p>
          {yara.status === 'no_rules'
            ? 'No rules are set up. Add a folder with rules in Settings.'
            : yara.status === 'ok'
              ? `${count(yara.matches.length, 'rule')} matched out of ${yara.rules_loaded.toLocaleString('en')}.`
              : clean(yara.error ?? 'The rules could not run.')}
        </p>
        <ul>
          {yara.matches.map((m, i) => (
            <li key={i}>
              <strong>{clean(m.rule)}</strong>:{' '}
              {typeof m.meta.description === 'string'
                ? clean(m.meta.description)
                : 'Its author gave no description.'}{' '}
              <span className="quiet">{clean(m.file)}</span>
            </li>
          ))}
        </ul>
        {yara.skipped.length > 0 && (
          <details>
            <summary>{count(yara.skipped.length, 'rule')} could not be used</summary>
            <List items={yara.skipped.map((s) => `${s.file}: ${s.error.split('\n')[0]}`)} />
          </details>
        )}
      </section>
      <Tool
        tool={capa}
        name="What it can do, according to capa"
        missing={busy ? 'Still working.' : 'capa only reads programs.'}
      >
        <p className="quiet">
          The groups come from ATT&CK, a public list of what attackers do. Normal programs do many of these
          things too.
        </p>
        {order.map(([group, list]) => (
          <details key={group} open={!!group}>
            <summary>
              <strong>{group || 'Not in ATT&CK'}</strong>.{' '}
              {group ? tactics[group] : 'Ordinary abilities with no link to an attack.'}
            </summary>
            <ul>
              {list.map((c, i) => (
                <li key={i}>
                  {clean(c.name)} <span className="quiet">{clean(c.technique)}</span>
                </li>
              ))}
            </ul>
          </details>
        ))}
      </Tool>
    </>
  )
}

function Code({ report, busy, deep }: { report: Report; busy: boolean; deep: boolean }) {
  const tool = (id: string) => report.tools.find((t) => t.tool === id)
  const rea = tool('rea')
  if (rea?.status === 'not_installed') {
    return (
      <p className="empty">
        Install REA (<code>npm.cmd i -g rea-agents</code>) for deep analysis.
      </p>
    )
  }
  const missing = busy
    ? 'Still working.'
    : deep
      ? "It doesn't read this kind of file."
      : 'Press Deep scan above to run it.'
  return (
    <>
      <p className="quiet">These are the tools' own answers. They are written for experts and for AI helpers.</p>
      <RawTool id="rea" tool={rea} missing={busy ? 'Still working.' : "It doesn't read this kind of file."} />
      <RawTool id="rea_analyze" tool={tool('rea_analyze')} missing={missing} />
      {tool('rea_managed') && <RawTool id="rea_managed" tool={tool('rea_managed')} missing={missing} />}
      <RawTool id="kuna" tool={tool('kuna')} missing={missing} />
      <RawTool id="floss" tool={tool('floss')} missing={missing} />
    </>
  )
}
