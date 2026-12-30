// One folder: what an installed app or a project is made of.
import { useState } from 'react'
import type { FolderReport, Program, Project } from './api'
import { type StudyProps, studyTabs } from './Study'
import { RawTool, Tabs } from './Tabs'
import { clean, count, levels, size } from './words'

export function FolderView(props: { report: FolderReport; busy: boolean; deep: boolean } & StudyProps) {
  const { report, busy, deep } = props
  const managed = report.tools.find((t) => t.tool === 'rea_managed')
  return (
    <Tabs
      start={props.compareWith ? 'Compare' : undefined}
      tabs={[
        { name: 'Folder map', body: () => <Map report={report} /> },
        { name: 'Programs', body: () => <Programs programs={report.programs} /> },
        {
          name: 'Code',
          body: () => (
            <>
              <RawTool
                id="rea_desktop"
                tool={report.tools.find((t) => t.tool === 'rea_desktop')}
                missing={
                  busy ? 'Still working.' : deep ? 'It gave no answer.' : 'Press Deep scan above to run it.'
                }
              />
              {managed && <RawTool id="rea_managed" tool={managed} missing="" />}
            </>
          ),
        },
        ...studyTabs(props),
      ]}
    />
  )
}

/** What the source code says, when the folder holds a project. */
function SourceCode({ project }: { project: Project }) {
  const files = project.outline.slice(0, 40)
  return (
    <section>
      <h3>Its source code</h3>
      <p>
        {project.languages
          .slice(0, 6)
          .map((l) => `${l.name} (${count(l.lines, 'line')})`)
          .join(', ') || 'No code was found'}
        .{' '}
        {project.license
          ? `Licence: ${clean(project.license)}.`
          : 'Basira found no licence, so ask its makers before you reuse any of it.'}
      </p>
      {project.starts.length > 0 && (
        <p>
          It starts in{' '}
          {project.starts.slice(0, 5).map((s, i) => (
            <span key={s.path}>
              {i > 0 && ', '}
              <code>{clean(s.path)}</code>
            </span>
          ))}
          .
        </p>
      )}
      {files.length > 0 && (
        <details>
          <summary>Its {files.length} main files and what they do</summary>
          <ul>
            {files.map((f) => (
              <li key={f.path}>
                <strong className="path">{clean(f.path)}</strong>, {count(f.lines, 'line')}
                {f.about && `. ${clean(f.about)}`}
              </li>
            ))}
          </ul>
        </details>
      )}
    </section>
  )
}

function Map({ report }: { report: FolderReport }) {
  const largest = Math.max(1, ...report.kinds.map((k) => k.bytes))
  const packed = report.programs.filter((p) => p.packed)
  // Windows signs many of its own files in a separate list, so its answer counts first.
  const unsigned = report.programs.filter((p) => p.signed === false && !p.trusted)
  const doubtful = report.programs.filter((p) => p.signed && p.trusted === false)
  return (
    <>
      <section>
        <h3>What it runs on</h3>
        <ul>
          {report.runtimes.map((r) => (
            <li key={r.name}>
              <strong>{r.name}</strong>. {clean(r.why)}
            </li>
          ))}
        </ul>
        {!report.runtimes.length && !report.project && <p>There are no programs in this folder.</p>}
      </section>
      {report.project && <SourceCode project={report.project} />}
      <section>
        <h3>Where the app's own logic probably is</h3>
        <p className="quiet">A guess from names, places and sizes. Study these files first.</p>
        <ol>
          {report.logic.map((l) => (
            <li key={l.path}>
              <strong className="path">{clean(l.path)}</strong>
              <br />
              {l.reasons.map(clean).join(' ')}
            </li>
          ))}
        </ol>
        {!report.logic.length && <p>Basira found no file that stands out.</p>}
      </section>
      <section>
        <h3>
          {count(report.files, 'file')}, {size(report.bytes)}
        </h3>
        <table>
          <tbody>
            {report.kinds.map((k) => (
              <tr key={k.name}>
                <th scope="row">{k.name}</th>
                <td>{k.files.toLocaleString('en')}</td>
                <td>{size(k.bytes)}</td>
                <td className="share">
                  <span style={{ width: `${(k.bytes / largest) * 100}%` }} />
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </section>
      <section>
        <h3>Packed and unsigned</h3>
        <Names
          title={`${count(packed.length, 'program')} packed`}
          text="Their code is compressed or hidden. Normal apps do this too, but it hides what they do."
          programs={packed}
        />
        <Names
          title={`${count(unsigned.length, 'program')} without a digital signature`}
          text="The files don't say who made them. That is common for free software."
          programs={unsigned}
        />
        {doubtful.length > 0 && (
          <Names
            title={`${count(doubtful.length, 'program')} with a signature that Windows does not accept`}
            text="The file was changed after signing, or Windows doesn't know who vouches for the signer. Look at these first."
            programs={doubtful}
          />
        )}
      </section>
      {report.notes.length > 0 && (
        <section>
          <h3>Good to know</h3>
          <ul>
            {report.notes.map((n) => (
              <li key={n}>{n}</li>
            ))}
          </ul>
        </section>
      )}
    </>
  )
}

function Names(props: { title: string; text: string; programs: Program[] }) {
  if (!props.programs.length) return <p>{props.title}.</p>
  return (
    <details>
      <summary>
        <strong>{props.title}</strong>. {props.text}
      </summary>
      <ul className="names">
        {props.programs.slice(0, 500).map((p) => (
          <li key={p.path}>{clean(p.path)}</li>
        ))}
      </ul>
    </details>
  )
}

function Programs({ programs }: { programs: Program[] }) {
  const [limit, setLimit] = useState(100)
  if (programs.length === 0)
    return (
      <section>
        <p>There are no programs in this folder, so nothing has a score.</p>
      </section>
    )
  return (
    <section>
      <p className="quiet">
        Highest score first; the folder's own score is the highest one here. To study one in full, drop that file into Basira by itself.
      </p>
      <table>
        <thead>
          <tr>
            <th>Score</th>
            <th>File</th>
            <th>Main reason</th>
          </tr>
        </thead>
        <tbody>
          {programs.slice(0, limit).map((p) => (
            <tr key={p.path}>
              <td>
                <span className={`badge ${p.level}`} title={levels[p.level].name}>
                  {p.score}
                </span>
              </td>
              <td className="path">
                {clean(p.path)}
                <br />
                <span className="quiet">
                  {[size(p.size), clean(p.company ?? '')].filter(Boolean).join(' · ')}
                </span>
              </td>
              <td>{clean(p.reason ?? 'Nothing added points.')}</td>
            </tr>
          ))}
        </tbody>
      </table>
      {programs.length > limit && <button onClick={() => setLimit(limit + 100)}>Show more</button>}
    </section>
  )
}
