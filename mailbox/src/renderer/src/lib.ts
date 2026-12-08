import { useCallback, useRef, useState } from 'react'
import type { AiKind, View } from '../../shared/mail'
import { api } from './api'

export function errorMessage(e: unknown): string {
  if (typeof e === 'string') return e
  if (e instanceof Error) return e.message
  return String(e)
}

export const userLabels = (labels: string[]): string[] => labels.filter((l) => !l.startsWith('\\'))

export const REPLY_EVENT = 'mailbox:reply'

export const VIEWS: [View, string][] = [
  ['inbox', 'Inbox'],
  ['starred', 'Starred'],
  ['pinned', 'Pinned'],
  ['snoozed', 'Snoozed'],
  ['sent', 'Sent'],
  ['drafts', 'Drafts'],
  ['all', 'All Mail']
]

export const viewName = (v: View): string =>
  v === 'screener' ? 'Screener' : v.startsWith('label:') ? v.slice(6) : (VIEWS.find(([x]) => x === v)?.[1] ?? v)

export function useAiStream(): {
  text: string
  running: boolean
  error: string
  start: (kind: AiKind, accountId: number, threadId: string) => Promise<void>
} {
  const [text, setText] = useState('')
  const [running, setRunning] = useState(false)
  const [error, setError] = useState('')
  const latest = useRef('')

  const start = useCallback(async (kind: AiKind, accountId: number, threadId: string) => {
    const reqId = crypto.randomUUID()
    latest.current = reqId
    setText('')
    setError('')
    setRunning(true)
    const off = api.onAiChunk((id, chunk) => {
      if (id === reqId) setText((t) => t + chunk)
    })
    try {
      await api.runAi(reqId, kind, accountId, threadId)
    } catch (e) {
      setError(errorMessage(e))
    } finally {
      off()
      if (latest.current === reqId) setRunning(false)
    }
  }, [])

  return { text, running, error, start }
}
