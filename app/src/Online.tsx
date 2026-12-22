// Getting a file from the internet: by link or by name. Nothing is downloaded
// until the user has seen the size and pressed Download.
import { listen } from '@tauri-apps/api/event'
import { type FormEvent, useEffect, useRef, useState } from 'react'
import { api, type Case, type Offer, type Package, type PackageFiles, type Source } from './api'
import { clean, size, sources } from './words'

interface Props {
  onCase: (c: Case) => void
}

/** Runs one question at a time and keeps its error. Late answers are dropped. */
function useAsk() {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const last = useRef(0)
  useEffect(
    () => () => {
      last.current = -1
    },
    [],
  )
  const ask = async <T,>(question: Promise<T>, use: (answer: T) => void) => {
    const mine = ++last.current
    setBusy(true)
    setError('')
    try {
      const answer = await question
      if (last.current === mine) use(answer)
    } catch (e) {
      if (last.current === mine) setError(String(e))
    } finally {
      if (last.current === mine) setBusy(false)
    }
  }
  return { busy, error, ask }
}

export function LinkForm({ onCase }: Props) {
  const [link, setLink] = useState('')
  const [offer, setOffer] = useState<Offer | null>(null)
  const { busy, error, ask } = useAsk()
  const submit = (e: FormEvent) => {
    e.preventDefault()
    setOffer(null)
    void ask(api.lookAtLink(link), setOffer)
  }
  return (
    <div className="online">
      <form className="row" onSubmit={submit}>
        <input
          autoFocus
          className="wide"
          aria-label="Link to a file"
          placeholder="https://example.com/setup.exe"
          value={link}
          onChange={(e) => {
            setLink(e.target.value)
            setOffer(null)
          }}
        />
        <button className="main" disabled={busy || !link.trim()}>
          Check the link
        </button>
      </form>
      <p className="quiet">Checking only asks for the size. Nothing is downloaded yet.</p>
      {busy && <p role="status">Asking the site...</p>}
      {error && <p role="alert">{clean(error)}</p>}
      {offer && <OfferBox key={offer.url} offer={offer} onCase={onCase} />}
    </div>
  )
}

export function NameForm({ onCase }: Props) {
  const [source, setSource] = useState<Source>('winget')
  const [name, setName] = useState('')
  const [found, setFound] = useState<Package[] | null>(null)
  const [files, setFiles] = useState<PackageFiles | null>(null)
  const [chosen, setChosen] = useState<Offer | null>(null)
  const { busy, error, ask } = useAsk()
  const reset = () => {
    setFound(null)
    setFiles(null)
    setChosen(null)
  }
  const submit = (e: FormEvent) => {
    e.preventDefault()
    reset()
    void ask(api.searchName(source, name), setFound)
  }
  const pick = (p: Package) =>
    ask(api.listFiles(p), (answer) => {
      setFiles(answer)
      setChosen(answer.files.length === 1 ? answer.files[0] : null)
    })
  return (
    <div className="online">
      <form className="row" onSubmit={submit}>
        <select
          aria-label="Where to look"
          value={source}
          onChange={(e) => {
            setSource(e.target.value as Source)
            reset()
          }}
        >
          {Object.entries(sources).map(([id, s]) => (
            <option key={id} value={id}>
              {s.name}
            </option>
          ))}
        </select>
        <input
          autoFocus
          className="wide"
          aria-label="Name"
          placeholder={sources[source].example}
          value={name}
          onChange={(e) => setName(e.target.value)}
        />
        <button className="main" disabled={busy || !name.trim()}>
          Search
        </button>
      </form>
      <p className="quiet">{sources[source].text} For an Android app, drop the APK file instead.</p>
      {busy && <p role="status">Asking...</p>}
      {error && <p role="alert">{clean(error)}</p>}
      {found && !files && (
        <>
          {!found.length && <p>Nothing was found with that name.</p>}
          {found.length > 0 && (
            <table>
              <thead>
                <tr>
                  <th>Name</th>
                  <th>Publisher</th>
                  <th>Version</th>
                  <th />
                </tr>
              </thead>
              <tbody>
                {found.map((p, i) => (
                  <tr key={i}>
                    <td>
                      <strong>{clean(p.name)}</strong>{' '}
                      <span className="quiet">{p.id !== p.name && clean(p.id)}</span>
                      <div className="quiet">{clean(p.description)}</div>
                    </td>
                    <td>{clean(p.publisher) || 'Not given'}</td>
                    <td>{clean(p.version)}</td>
                    <td>
                      <button disabled={busy} aria-label={`Choose ${clean(p.name)}`} onClick={() => pick(p)}>
                        Choose
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </>
      )}
      {files && (
        <>
          <p>
            <strong>{clean(files.package.name)}</strong> {clean(files.package.version)}
            {files.package.publisher && `, from ${clean(files.package.publisher)}`}{' '}
            <button
              onClick={() => {
                setFiles(null)
                setChosen(null)
              }}
            >
              Back to the list
            </button>
          </p>
          {!files.files.length && <p>This version offers no files.</p>}
          {files.files.length > 1 && (
            <label>
              File{' '}
              <select
                value={chosen?.url ?? ''}
                onChange={(e) => setChosen(files.files.find((f) => f.url === e.target.value) ?? null)}
              >
                <option value="">Pick one of {files.files.length} files</option>
                {files.files.map((f) => (
                  <option key={f.url} value={f.url}>
                    {clean(f.name)} {f.size !== null && `(${size(f.size)})`}
                  </option>
                ))}
              </select>
            </label>
          )}
          {chosen && <OfferBox key={chosen.url} offer={chosen} onCase={onCase} />}
        </>
      )}
    </div>
  )
}

/** Shows what would be downloaded and asks. Large files need a second yes. */
function OfferBox({ offer, onCase }: { offer: Offer } & Props) {
  const [limit, setLimit] = useState<number | null>(null)
  const [sure, setSure] = useState(false)
  const [got, setGot] = useState(0)
  const { busy, error, ask } = useAsk()
  useEffect(() => {
    api.settings().then(
      (s) => setLimit(s.config.network.ask_over_mb),
      () => setLimit(0),
    )
    const stop = listen<number>('download', (e) => setGot(e.payload))
    return () => void stop.then((f) => f())
  }, [])
  if (limit === null) return null
  const large = offer.size === null || offer.size > limit * 1024 * 1024
  const total = offer.size === null ? 'an unknown size' : size(offer.size)
  return (
    <div className="offer">
      <p>
        <strong>{clean(offer.name)}</strong>, {total}, from {clean(offer.host)}
      </p>
      <p className="quiet">
        {offer.checksum
          ? 'The site gives a checksum, so Basira can check that the file arrives unchanged.'
          : 'There is no checksum for this file, so Basira cannot check that it is the original.'}{' '}
        It is saved as a read-only copy and never run.
      </p>
      {busy ? (
        <div className="row">
          <p role="status" className="working">
            Downloading: {size(got)}
            {offer.size !== null && ` of ${size(offer.size)}`}
          </p>
          <button onClick={() => void api.stopDownload()}>Stop</button>
        </div>
      ) : (
        <>
          {large && (
            <label className="check">
              <input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} />
              {offer.size === null
                ? 'The site does not say how large it is. It could use up to 500 MB of my data.'
                : `This is more than ${limit} MB. Use ${total} of my data.`}
            </label>
          )}
          <button
            className="main"
            disabled={large && !sure}
            onClick={() => {
              setGot(0)
              void ask(api.download(offer), onCase)
            }}
          >
            {offer.size === null ? 'Download' : `Download ${total}`}
          </button>
        </>
      )}
      {error && <p role="alert">{clean(error)}</p>}
    </div>
  )
}
