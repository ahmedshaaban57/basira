import { render, screen } from '@testing-library/react'
import { expect, test, vi } from 'vitest'
import { App } from './App'

vi.mock('@tauri-apps/api/core', () => ({ invoke: async () => '0.1.0' }))

test('shows the version from the Rust side', async () => {
  render(<App />)
  expect(await screen.findByText(/Version 0\.1\.0/)).toBeTruthy()
})
