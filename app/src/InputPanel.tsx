// Where people add something: drop it, browse, paste a link or type a name.
import { getCurrentWebview } from '@tauri-apps/api/webview'
import { open } from '@tauri-apps/plugin-dialog'
import { useEffect, useState } from 'react'
import type { Case } from './api'
import { Installed } from './Installed'
import { LinkForm, NameForm } from './Online'

export function InputPanel(props: {
  busy: boolean
  onAdd: (paths: string[]) => void
  onCase: (c: Case) => void
  onProblem: (e: unknown) => void
}) {
  const { busy, onAdd, onProblem } = props
  const [over, setOver] = useState(false)
  const [online, setOnline] = useState<'apps' | 'link' | 'name' | null>(null)
  const toggle = (what: 'apps' | 'link' | 'name') => setOnline(online === what ? null : what)
  const done = (c: Case) => {
    setOnline(null)
    props.onCase(c)
  }

  useEffect(() => {
    const stop = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === 'drop') onAdd(payload.paths)
      setOver(payload.type === 'enter' || payload.type === 'over')
    })
    stop.catch(onProblem)
    return () => void stop.then((f) => f(), () => {})
  }, [onAdd, onProblem])

  const browse = async (directory: boolean) => {
    try {
      const picked = await open({ directory, multiple: !directory })
      if (picked) onAdd(Array.isArray(picked) ? picked : [picked])
    } catch (e) {
      onProblem(e)
    }
  }

  return (
    <section className={over ? 'drop over' : 'drop'} aria-label="Add something to study">
      <p className="big">{busy ? 'Copying it in...' : 'Drop a file or a folder here'}</p>
      <div className="row">
        <button disabled={busy} onClick={() => browse(false)}>
          Browse files
        </button>
        <button disabled={busy} onClick={() => browse(true)}>
          Browse folders
        </button>
        <button aria-expanded={online === 'apps'} onClick={() => toggle('apps')}>
          Installed apps
        </button>
        <button aria-expanded={online === 'link'} onClick={() => toggle('link')}>
          Paste a link
        </button>
        <button aria-expanded={online === 'name'} onClick={() => toggle('name')}>
          Type a name
        </button>
      </div>
      {online === 'apps' && (
        <Installed
          busy={busy}
          onProblem={onProblem}
          onAdd={(paths) => {
            setOnline(null)
            onAdd(paths)
          }}
        />
      )}
      {online === 'link' && <LinkForm onCase={done} />}
      {online === 'name' && <NameForm onCase={done} />}
    </section>
  )
}
