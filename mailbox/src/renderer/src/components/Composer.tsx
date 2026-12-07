import { useEffect, useState } from 'react'
import type { Account, Draft } from '../../../shared/mail'
import { api } from '../api'
import { errorMessage, useAiStream } from '../lib'

export default function Composer({
  accounts,
  initial,
  aiThread,
  onClose,
  onQueued,
  onError
}: {
  accounts: Account[]
  initial: Draft
  aiThread?: { accountId: number; threadId: string }
  onClose: () => void
  onQueued: (r: { id: number; sendAt: number }) => void
  onError: (msg: string) => void
}) {
  const [draft, setDraft] = useState<Draft>(initial)
  const [later, setLater] = useState('')
  const ai = useAiStream()
  const set = (patch: Partial<Draft>): void => setDraft((d) => ({ ...d, ...patch }))

  useEffect(() => {
    if (aiThread) ai.start('reply', aiThread.accountId, aiThread.threadId)
  }, [])

  useEffect(() => {
    if (aiThread && ai.text) set({ text: ai.text })
  }, [aiThread, ai.text])

  const send = async (at: number | null): Promise<void> => {
    try {
      onQueued(await api.send(draft, at))
      onClose()
    } catch (e) {
      onError(errorMessage(e))
    }
  }

  const laterAt = later ? new Date(later).getTime() : NaN

  return (
    <div className="composer">
      <label>
        From
        <select value={draft.accountId} onChange={(e) => set({ accountId: Number(e.target.value) })}>
          {accounts.map((a) => (
            <option key={a.id} value={a.id}>
              {a.email}
            </option>
          ))}
        </select>
      </label>
      <input placeholder="To" value={draft.to} onChange={(e) => set({ to: e.target.value })} />
      <input placeholder="Cc" value={draft.cc ?? ''} onChange={(e) => set({ cc: e.target.value })} />
      <input placeholder="Subject" value={draft.subject} onChange={(e) => set({ subject: e.target.value })} />
      <textarea
        value={draft.text}
        readOnly={ai.running}
        onChange={(e) => set({ text: e.target.value })}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && e.metaKey) send(null)
        }}
      />
      {ai.error && <div className="error">{ai.error}</div>}
      <div className="composer-actions">
        <button onClick={() => send(null)}>Send</button>
        <input type="datetime-local" value={later} onChange={(e) => setLater(e.target.value)} />
        <button disabled={!(laterAt > Date.now())} onClick={() => send(laterAt)}>
          Send later
        </button>
        <button onClick={onClose}>Discard</button>
      </div>
    </div>
  )
}
