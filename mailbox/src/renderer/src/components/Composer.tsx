import { useEffect, useRef, useState } from 'react'
import type { Account, Attachment, Draft, Template } from '../../../shared/mail'
import { api } from '../api'
import { errorMessage, useAiStream } from '../lib'
import Icon, { IconButton } from './Icon'

const AUTOSAVE_MS = 2000
const MAX_ATTACH_BYTES = 25 * 1024 * 1024

const readAttachment = (f: File): Promise<Attachment> =>
  new Promise((resolve, reject) => {
    const r = new FileReader()
    r.onload = () =>
      resolve({
        name: f.name,
        mime: f.type || 'application/octet-stream',
        dataB64: String(r.result).replace(/^data:[^,]*,/, '')
      })
    r.onerror = () => reject(r.error)
    r.readAsDataURL(f)
  })

const formatSize = (n: number): string =>
  n < 1024 * 1024 ? `${Math.max(1, Math.round(n / 1024))} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`

const b64Bytes = (a: Attachment): number => Math.floor((a.dataB64.length * 3) / 4)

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
  onQueued: (r: { id: number; sendAt: number }, draft: Draft) => void
  onError: (msg: string) => void
}) {
  const [draft, setDraft] = useState<Draft>(initial)
  const [later, setLater] = useState('')
  const [templates, setTemplates] = useState<Template[]>([])
  const [tplName, setTplName] = useState<string | null>(null)
  const [attachError, setAttachError] = useState('')
  const fileInput = useRef<HTMLInputElement>(null)
  const attachments = draft.attachments ?? []
  const ai = useAiStream()
  const sig = useRef('')
  const savedId = useRef<string | null>(initial.draftMessageId ?? null)
  const chain = useRef<Promise<void>>(Promise.resolve())
  const closed = useRef(false)
  const sending = useRef(false)
  const started = useRef(false)
  const [busy, setBusy] = useState(false)
  const set = (patch: Partial<Draft>): void => setDraft((d) => ({ ...d, ...patch }))

  useEffect(() => {
    if (started.current) return
    started.current = true
    if (aiThread) ai.start('reply', aiThread.accountId, aiThread.threadId)
    if (initial.draftMessageId) return
    api
      .signature(initial.accountId)
      .then((text) => {
        if (!text.trim()) return
        sig.current = `\n\n-- \n${text}`
        setDraft((d) => ({ ...d, text: d.text + sig.current }))
      })
      .catch((e) => onError(errorMessage(e)))
  }, [])

  useEffect(() => {
    const blank = !draft.to && !draft.subject && (!draft.text.trim() || draft.text === sig.current)
    if (draft === initial || blank) return
    const t = setTimeout(() => {
      chain.current = chain.current.then(async () => {
        if (closed.current) return
        try {
          savedId.current = await api.draftSave({ ...draft, draftMessageId: undefined, remindDays: undefined }, savedId.current)
        } catch (e) {
          onError(errorMessage(e))
        }
      })
    }, AUTOSAVE_MS)
    return () => clearTimeout(t)
  }, [draft])

  useEffect(() => {
    api.listTemplates().then(setTemplates).catch((e) => onError(errorMessage(e)))
  }, [])

  const insertTemplate = (id: string): void => {
    const t = templates.find((x) => x.id === Number(id))
    if (!t) return
    setDraft((d) => ({
      ...d,
      subject: d.subject || t.subject,
      text: d.text ? `${d.text}\n${t.text}` : t.text
    }))
  }

  const saveTemplate = async (): Promise<void> => {
    if (!tplName?.trim()) return
    try {
      const t = await api.saveTemplate(tplName.trim(), draft.subject, draft.text)
      setTemplates((ts) => [...ts, t])
      setTplName(null)
    } catch (e) {
      onError(errorMessage(e))
    }
  }

  const attach = async (files: FileList | null): Promise<void> => {
    if (!files?.length) return
    try {
      const added = await Promise.all(Array.from(files).map(readAttachment))
      const total = [...attachments, ...added].reduce((n, a) => n + b64Bytes(a), 0)
      if (total > MAX_ATTACH_BYTES) {
        setAttachError('Attachments exceed 25 MB')
        return
      }
      setAttachError('')
      set({ attachments: [...attachments, ...added] })
    } catch (e) {
      setAttachError(errorMessage(e))
    }
  }

  useEffect(() => {
    if (aiThread && ai.text) set({ text: ai.text + sig.current })
  }, [aiThread, ai.text])

  const settle = async (): Promise<void> => {
    closed.current = true
    await chain.current
  }

  const send = async (at: number | null, archive = false): Promise<void> => {
    if (sending.current) return
    sending.current = true
    setBusy(true)
    await settle()
    const queued = { ...draft, draftMessageId: savedId.current ?? undefined }
    try {
      onQueued(await api.send(queued, at), queued)
    } catch (e) {
      closed.current = false
      sending.current = false
      setBusy(false)
      onError(errorMessage(e))
      return
    }
    onClose()
    if (archive && draft.inReplyTo) api.archiveReplied(draft.accountId, draft.inReplyTo).catch((e) => onError(errorMessage(e)))
  }

  const discard = async (): Promise<void> => {
    await settle()
    if (savedId.current) await api.draftDelete(draft.accountId, savedId.current).catch((e) => onError(errorMessage(e)))
    onClose()
  }

  const laterAt = later ? new Date(later).getTime() : NaN

  return (
    <section className="composer" aria-label="Compose message">
      <h2 className="composer-title">{draft.inReplyTo ? 'Reply' : 'New message'}</h2>
      <label className="composer-from">
        From
        <select value={draft.accountId} onChange={(e) => set({ accountId: Number(e.target.value) })}>
          {accounts.map((a) => (
            <option key={a.id} value={a.id}>
              {a.email}
            </option>
          ))}
        </select>
      </label>
      <input aria-label="To" placeholder="To" value={draft.to} onChange={(e) => set({ to: e.target.value })} />
      <input aria-label="Cc" placeholder="Cc" value={draft.cc ?? ''} onChange={(e) => set({ cc: e.target.value })} />
      <input aria-label="Subject" placeholder="Subject" value={draft.subject} onChange={(e) => set({ subject: e.target.value })} />
      <textarea
        aria-label="Message"
        placeholder="Write your message. Markdown is supported."
        value={draft.text}
        readOnly={ai.running}
        onChange={(e) => set({ text: e.target.value })}
        onKeyDown={(e) => {
          if (e.key === 'Enter' && e.metaKey) send(null)
        }}
      />
      <div className="composer-extras">
        <select value="" onChange={(e) => insertTemplate(e.target.value)} aria-label="Insert template">
          <option value="">Insert template</option>
          {templates.map((t) => (
            <option key={t.id} value={t.id}>
              {t.name}
            </option>
          ))}
        </select>
        {tplName === null ? (
          <button onClick={() => setTplName('')}>Save as template</button>
        ) : (
          <>
            <input
              autoFocus
              placeholder="Template name"
              value={tplName}
              onChange={(e) => setTplName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') saveTemplate()
              }}
            />
            <button disabled={!tplName.trim()} onClick={saveTemplate}>
              Save
            </button>
            <button onClick={() => setTplName(null)}>Cancel</button>
          </>
        )}
        <IconButton name="clip" label="Attach files" onClick={() => fileInput.current?.click()} />
        <select
          value={draft.remindDays ?? 0}
          onChange={(e) => set({ remindDays: Number(e.target.value) || undefined })}
          aria-label="Remind me if no reply"
        >
          <option value={0}>No reminder</option>
          <option value={1}>Remind in 1 day</option>
          <option value={3}>Remind in 3 days</option>
          <option value={7}>Remind in 1 week</option>
        </select>
        <input
          ref={fileInput}
          type="file"
          multiple
          hidden
          onChange={(e) => {
            attach(e.target.files)
            e.target.value = ''
          }}
        />
        {attachments.map((a, i) => (
          <span key={`${a.name}:${i}`} className="attach-chip">
            {a.name} ({formatSize(b64Bytes(a))})
            <button
              aria-label={`Remove ${a.name}`}
              onClick={() => set({ attachments: attachments.filter((_, j) => j !== i) })}
            >
              <Icon name="x" />
            </button>
          </span>
        ))}
      </div>
      {attachError && <div className="error">{attachError}</div>}
      {ai.error && <div className="error">{ai.error}</div>}
      <div className="composer-actions">
        <button className="primary" disabled={busy} onClick={() => send(null)}>
          {busy ? 'Sending…' : 'Send'}
        </button>
        {draft.inReplyTo && (
          <button disabled={busy} onClick={() => send(null, true)}>
            Send &amp; Archive
          </button>
        )}
        <input type="datetime-local" aria-label="Send later at" value={later} onChange={(e) => setLater(e.target.value)} />
        <button disabled={busy || !(laterAt > Date.now())} onClick={() => send(laterAt)}>
          Send later
        </button>
        <IconButton name="trash" label="Discard draft" className="danger push-end" onClick={discard} />
      </div>
    </section>
  )
}
