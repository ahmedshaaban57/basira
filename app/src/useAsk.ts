// Asks the Rust side for something and keeps the answer, the wait and the error.
import { useEffect, useRef, useState } from 'react'

/** Runs one question at a time and keeps its error. Late answers are dropped. */
export function useAsk() {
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
