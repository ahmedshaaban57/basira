import { getCurrentWebview } from '@tauri-apps/api/webview'
import { open } from '@tauri-apps/plugin-dialog'
import { useEffect, useState } from 'react'

export function InputPanel(props: {
  busy: boolean
  onAdd: (paths: string[]) => void
  onProblem: (e: unknown) => void
}) {
  const { busy, onAdd, onProblem } = props
  const [over, setOver] = useState(false)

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
        <button disabled title="Coming in the next phase">
          Paste a link
        </button>
        <button disabled title="Coming in the next phase">
          Type a name
        </button>
      </div>
    </section>
  )
}
