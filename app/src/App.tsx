import { invoke } from '@tauri-apps/api/core'
import { useEffect, useState } from 'react'

export function App() {
  const [version, setVersion] = useState('')

  useEffect(() => {
    invoke<string>('app_version').then(setVersion, () => setVersion('unknown'))
  }, [])

  return (
    <main>
      <h1>Basira Studio</h1>
      <p>Version {version}. The scanner screen arrives in phase 4.</p>
    </main>
  )
}
