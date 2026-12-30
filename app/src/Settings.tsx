// The Settings page. It changes the same file that the `basira` command reads.
import { open } from '@tauri-apps/plugin-dialog'
import { useEffect, useState } from 'react'
import { api, type Config, type LookupService, type ToolReport } from './api'
import { clean, lookups, toolName, toolPurpose, toolStatus } from './words'

const paths: { key: string; name: string; folder?: boolean }[] = [
  { key: 'diec_path', name: 'Detect It Easy (diec.exe)' },
  { key: 'capa_path', name: 'capa (capa.exe)' },
  { key: 'capa_rules', name: "capa's rules", folder: true },
  { key: 'capa_signatures', name: "capa's library signatures", folder: true },
  { key: 'capa_rs_path', name: 'capa-rs, used instead of capa' },
  { key: 'floss_path', name: 'FLOSS (floss.exe)' },
  { key: 'rea_path', name: 'REA (rea.cmd)' },
  { key: 'rea_temp', name: "REA's temporary files, in a path without dots", folder: true },
  { key: 'kuna_path', name: 'Kuna (kuna.exe)' },
]

export function Settings(props: { onTheme: (theme: Config['theme']) => void }) {
  const [config, setConfig] = useState<Config | null>(null)
  const [file, setFile] = useState<string | null>(null)
  const [tools, setTools] = useState<ToolReport[] | null>(null)
  const [message, setMessage] = useState('')

  const checkTools = () => {
    setTools(null)
    api.tools().then(setTools, (e) => {
      setTools([])
      setMessage(String(e))
    })
  }
  useEffect(() => {
    api.settings().then(
      (s) => {
        setConfig(s.config)
        setFile(s.path)
      },
      (e) => setMessage(String(e)),
    )
    checkTools()
  }, [])

  if (!config) return <p className="empty">{message || 'Loading...'}</p>
  const change = (part: Partial<Config>) => {
    setConfig({ ...config, ...part })
    setMessage('')
  }
  const setPath = (key: string, value: string) =>
    change({ tools: { ...config.tools, [key]: value || null } })
  const setNetwork = (part: Partial<Config['network']>) =>
    change({ network: { ...config.network, ...part } })
  const setHelper = (part: Partial<Config['helper']>) => change({ helper: { ...config.helper, ...part } })
  const helper = (key: 'url' | 'ollama_url' | 'model', label: string) => (
    <label>
      {label}
      <input value={config.helper[key]} onChange={(e) => setHelper({ [key]: e.target.value })} />
    </label>
  )
  const pick = async (directory: boolean, use: (path: string) => void) => {
    const picked = await open({ directory }).catch((e) => setMessage(String(e)))
    if (typeof picked === 'string') use(picked)
  }
  const save = () =>
    api.saveSettings(config).then(
      () => {
        props.onTheme(config.theme)
        setMessage('Saved. New scans use these settings.')
        checkTools()
      },
      (e) => setMessage(String(e)),
    )
  const seconds = (key: 'normal_seconds' | 'deep_seconds', label: string) => (
    <label>
      {label}
      <input
        type="number"
        min={1}
        value={config.timeouts[key]}
        onChange={(e) =>
          change({ timeouts: { ...config.timeouts, [key]: Math.max(0, Math.trunc(Number(e.target.value))) } })
        }
      />
    </label>
  )

  return (
    <form
      className="settings"
      onSubmit={(e) => {
        e.preventDefault()
        save()
      }}
    >
      <h2>Settings</h2>
      <section>
        <h3>Look</h3>
        <label>
          Colours
          <select value={config.theme} onChange={(e) => change({ theme: e.target.value as Config['theme'] })}>
            <option value="system">Same as Windows</option>
            <option value="light">Light</option>
            <option value="dark">Dark</option>
          </select>
        </label>
      </section>
      <section>
        <h3>Scans</h3>
        <label className="check">
          <input type="checkbox" checked={config.deep} onChange={(e) => change({ deep: e.target.checked })} />
          Always do a deep scan. It can take many minutes for each file.
        </label>
        {seconds('normal_seconds', 'Seconds each tool may take')}
        {seconds('deep_seconds', 'Seconds each tool may take in a deep scan')}
      </section>
      <section>
        <h3>YARA rule folders</h3>
        <ul>
          {config.rule_folders.map((f) => (
            <li key={f} className="row">
              <span className="path">{f}</span>
              <button
                type="button"
                onClick={() => change({ rule_folders: config.rule_folders.filter((x) => x !== f) })}
              >
                Take off the list
              </button>
            </li>
          ))}
        </ul>
        {!config.rule_folders.length && <p>None yet, so scans don't use YARA rules.</p>}
        <button
          type="button"
          onClick={() =>
            pick(true, (f) => change({ rule_folders: [...new Set([...config.rule_folders, f])] }))
          }
        >
          Add a folder
        </button>
      </section>
      <section>
        <h3>Internet</h3>
        <p className="quiet">Basira goes online only when you press a button for it.</p>
        <label>
          Ask twice before a download over this many MB
          <input
            type="number"
            min={0}
            value={config.network.ask_over_mb}
            onChange={(e) => setNetwork({ ask_over_mb: Math.max(0, Math.trunc(Number(e.target.value))) })}
          />
        </label>
        <label className="check">
          <input
            type="checkbox"
            checked={config.network.allow_http}
            onChange={(e) => setNetwork({ allow_http: e.target.checked })}
          />
          Also allow http links. Others on the way can read and change such downloads.
        </label>
        <p className="quiet">
          These services need your own free key. Basira sends them a file's SHA-256 only, never the file. The
          key is saved as plain text in the settings file.
        </p>
        {(Object.keys(lookups) as LookupService[]).map((service) => {
          const { name, text } = lookups[service]
          const set = (part: { enabled?: boolean; key?: string }) =>
            setNetwork({ [service]: { ...config.network[service], ...part } })
          return (
            <div key={service}>
              <label className="check">
                <input
                  type="checkbox"
                  checked={config.network[service].enabled}
                  onChange={(e) => set({ enabled: e.target.checked })}
                />
                <span>
                  Use {name}. It {text}
                </span>
              </label>
              {config.network[service].enabled && (
                <label>
                  {name} key
                  <input
                    type="password"
                    autoComplete="off"
                    value={config.network[service].key}
                    onChange={(e) => set({ key: e.target.value })}
                  />
                </label>
              )}
            </div>
          )
        })}
      </section>
      <section>
        <h3>Ask your own AI</h3>
        <p className="quiet">
          Sends a short text about a case to your own AI helper. You see the text first, and the file is never sent.
        </p>
        <label className="check">
          <input
            type="checkbox"
            checked={config.helper.enabled}
            onChange={(e) => setHelper({ enabled: e.target.checked })}
          />
          Show "Ask your own AI" in the Report tab
        </label>
        {config.helper.enabled && (
          <>
            {helper('url', 'Address of your own AI helper. Leave it empty to use Ollama')}
            {helper('ollama_url', 'Address of Ollama')}
            {helper('model', 'Model in Ollama')}
          </>
        )}
      </section>
      <section>
        <h3>Outside tools</h3>
        <p className="quiet">All of them are optional. Basira finds most of them by itself.</p>
        {!tools ? (
          <p role="status">Checking which tools are installed...</p>
        ) : (
          <table>
            <tbody>
              {tools.map((t) => (
                <tr key={t.tool}>
                  <th scope="row">
                    {toolName(t.tool)} <span className="quiet">{clean(t.version ?? '')}</span>
                  </th>
                  <td>{toolStatus[t.status]}</td>
                  <td>
                    {toolPurpose[t.tool]}{' '}
                    {clean(t.message.replace(/^(Installed|Not installed)\. ?/, ''))}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        <details>
          <summary>Where the tools are</summary>
          {paths.map((p) => (
            <label key={p.key}>
              {p.name}
              <span className="row">
                <input
                  value={config.tools[p.key] ?? ''}
                  placeholder="Not set"
                  onChange={(e) => setPath(p.key, e.target.value)}
                />
                <button type="button" onClick={() => pick(!!p.folder, (f) => setPath(p.key, f))}>
                  Browse
                </button>
              </span>
            </label>
          ))}
        </details>
      </section>
      <div className="row save">
        <button type="submit" className="main">
          Save
        </button>
        <span role="status">{message}</span>
      </div>
      {file && <p className="quiet path">Saved in {file}</p>}
    </form>
  )
}
