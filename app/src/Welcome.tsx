// What people see before the first case: what Basira does, and ready examples.
import type { Example } from './api'

const examples: { id: Example; title: string; text: string; button: string }[] = [
  {
    id: 'program',
    title: 'Study a program',
    text: 'See who made Notepad, what it is built with and what it can do.',
    button: 'Try with Notepad',
  },
  {
    id: 'project',
    title: 'Study source code',
    text: 'A small notes app in Python: its parts, its libraries and how to build your own.',
    button: 'Try a small project',
  },
  {
    id: 'versions',
    title: 'Compare two versions',
    text: 'The same notes app, older and newer. See what was added.',
    button: 'Try a comparison',
  },
]

export function Welcome(props: { busy: boolean; onExample: (which: Example) => void }) {
  return (
    <div className="welcome">
      <section className="hero">
        <h2>Find out how an app is built</h2>
        <p>
          Give Basira an app, a file, a folder or a link. It reads the files without running them, says in plain
          words what is inside, and writes messages that help an AI build your own app of the same kind.
        </p>
      </section>
      <ol className="how">
        <li>
          <strong>Add something</strong>
          <span>Drop it in the box above, or use one of the buttons.</span>
        </li>
        <li>
          <strong>Read the result</strong>
          <span>Each tab answers one question. Start with the first one.</span>
        </li>
        <li>
          <strong>Use it</strong>
          <span>The Report tab saves everything and has the messages for an AI.</span>
        </li>
      </ol>
      <h3>No file at hand? Try an example</h3>
      <div className="examples">
        {examples.map((e) => (
          <section key={e.id} className={e.id}>
            <h3>{e.title}</h3>
            <p>{e.text}</p>
            <button className="main" disabled={props.busy} onClick={() => props.onExample(e.id)}>
              {e.button}
            </button>
          </section>
        ))}
      </div>
    </div>
  )
}
