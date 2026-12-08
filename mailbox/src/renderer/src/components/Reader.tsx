import { useCallback, useEffect, useState } from 'react'
import { openUrl } from '@tauri-apps/plugin-opener'
import { replyHeaders, replySubject, type Draft, type Invite, type MessageRow } from '../../../shared/mail'
import { api } from '../api'
import { REPLY_EVENT, errorMessage, useAiStream, userLabels } from '../lib'
import MailFrame from './MailFrame'
import Icon, { IconButton } from './Icon'

function formatSize(n: number): string {
  if (n < 1024) return `${n} B`
  return n < 1048576 ? `${Math.round(n / 1024)} KB` : `${(n / 1048576).toFixed(1)} MB`
}

function snoozeTime(kind: string): number {
  const d = new Date()
  if (kind === 'hour') return d.getTime() + 3600_000
  d.setHours(8, 0, 0, 0)
  if (kind === 'monday') d.setDate(d.getDate() + (((8 - d.getDay()) % 7) || 7))
  else d.setDate(d.getDate() + 1)
  return d.getTime()
}

function InviteCard({ id, onError }: { id: number; onError: (msg: string) => void }) {
  const [invite, setInvite] = useState<Invite | null>(null)
  const [answer, setAnswer] = useState<boolean | null>(null)

  useEffect(() => {
    api.inviteParse(id).then(setInvite, (e) => onError(errorMessage(e)))
  }, [id, onError])

  const respond = async (accept: boolean): Promise<void> => {
    try {
      await api.inviteRespond(id, accept)
      setAnswer(accept)
    } catch (e) {
      onError(errorMessage(e))
    }
  }

  if (!invite) return null
  return (
    <div className="invite-card">
      <div className="invite-info">
        <b>{invite.summary}</b>
        <div className="invite-meta">
          {invite.startMs === null ? invite.start : new Date(invite.startMs).toLocaleString()} · {invite.organizer}
        </div>
      </div>
      {answer === null ? (
        <>
          <button onClick={() => respond(true)}>Accept</button>
          <button onClick={() => respond(false)}>Decline</button>
        </>
      ) : (
        <span>{answer ? 'Accepted' : 'Declined'}</span>
      )}
    </div>
  )
}

export default function Reader({
  accountId,
  threadId,
  screener,
  labels,
  onReply,
  onClosed,
  onError
}: {
  accountId: number
  threadId: string
  screener: boolean
  labels: string[]
  onReply: (draft: Draft, withAi: boolean) => void
  onClosed: () => void
  onError: (msg: string) => void
}) {
  const [msgs, setMsgs] = useState<MessageRow[]>([])
  const [loadImages, setLoadImages] = useState(false)
  const [loaded, setLoaded] = useState(false)
  const ai = useAiStream()
  const sender = msgs.at(-1)?.from_email ?? null
  const hasHtml = msgs.some((m) => m.html)

  useEffect(() => {
    setLoadImages(false)
    if (sender) api.imageSenderAllowed(sender).then(setLoadImages).catch(() => {})
  }, [sender])

  const load = useCallback(async () => {
    try {
      const rows = await api.thread(accountId, threadId)
      setMsgs(rows)
    } catch (e) {
      onError(errorMessage(e))
    } finally {
      setLoaded(true)
    }
  }, [accountId, threadId, onError])

  useEffect(() => {
    load()
    return api.onMailChanged(load)
  }, [load])

  useEffect(() => {
    let cancelled = false
    api
      .thread(accountId, threadId)
      .then(async (rows) => {
        for (const m of rows) if (m.seen === 0 && !cancelled) await api.setSeen(m.id, true)
      })
      .catch((e) => onError(errorMessage(e)))
    return () => {
      cancelled = true
    }
  }, [accountId, threadId, onError])

  const run = async (fn: () => Promise<void>): Promise<void> => {
    try {
      await fn()
      onClosed()
    } catch (e) {
      onError(errorMessage(e))
    }
  }

  const reply = (withAi: boolean): void => {
    const m = msgs[msgs.length - 1]
    if (!m) return
    const mine = m.from_addr.toLowerCase().includes(m.account_email.toLowerCase())
    onReply(
      {
        accountId,
        to: mine ? m.to_addr : m.from_addr,
        subject: replySubject(m.subject),
        text: '',
        ...replyHeaders(m)
      },
      withAi
    )
  }

  useEffect(() => {
    const onKey = (): void => reply(false)
    window.addEventListener(REPLY_EVENT, onKey)
    return () => window.removeEventListener(REPLY_EVENT, onKey)
  })

  const act = async (fn: () => Promise<unknown>): Promise<void> => {
    try {
      await fn()
    } catch (e) {
      onError(errorMessage(e))
    }
  }

  const saveAttachment = (id: number, index: number): Promise<void> =>
    act(async () => onError(`Saved to ${await api.saveAttachment(id, index)}`))

  const unsubscribe = async (id: number): Promise<void> => {
    try {
      const r = await api.unsubscribe(id)
      if (r === 'done') onError('Unsubscribe request sent')
      else await openUrl(r.open)
    } catch (e) {
      onError(errorMessage(e))
    }
  }

  const last = msgs[msgs.length - 1]
  const threadLabels = [...new Set(msgs.flatMap((m) => m.labels))]
  const mine = userLabels(threadLabels)
  const inInbox = threadLabels.includes('\\Inbox')
  const starred = msgs.some((m) => m.flagged === 1)
  const pinned = msgs.some((m) => m.pinned === 1)

  if (!loaded) return <div className="spinner" role="status" aria-label="Loading" />

  return (
    <div className="reader">
      <div className="reader-head">
        <div className="toolbar" role="toolbar" aria-label="Conversation actions">
          <div className="tb-group">
            <button className="primary" onClick={() => reply(false)}>
              Reply
            </button>
            {inInbox ? (
              <IconButton name="archive" label="Archive" onClick={() => run(() => api.archive(accountId, threadId))} />
            ) : (
              <button onClick={() => act(() => api.label(accountId, threadId, '\\Inbox', true))}>Move to Inbox</button>
            )}
          </div>
          <div className="tb-group">
            <IconButton
              name="star"
              label={starred ? 'Unstar' : 'Star'}
              filled={starred}
              pressed={starred}
              onClick={() => act(() => api.star(accountId, threadId, !starred))}
            />
            <IconButton
              name="pin"
              label={pinned ? 'Unpin' : 'Pin'}
              filled={pinned}
              pressed={pinned}
              onClick={() => act(() => api.pin(accountId, threadId, !pinned))}
            />
            <IconButton name="mail" label="Mark unread" onClick={() => run(() => api.setSeen(msgs[msgs.length - 1].id, false))} />
            <select aria-label="Add label" value="" onChange={(e) => act(() => api.label(accountId, threadId, e.target.value, true))}>
              <option value="" disabled>
                Label
              </option>
              {labels
                .filter((l) => !mine.includes(l))
                .map((l) => (
                  <option key={l}>{l}</option>
                ))}
            </select>
            <select
              aria-label="Snooze"
              value=""
              onChange={(e) => run(() => api.snooze(accountId, threadId, snoozeTime(e.target.value)))}
            >
              <option value="" disabled>
                Snooze
              </option>
              <option value="hour">1 hour</option>
              <option value="tomorrow">Tomorrow 8am</option>
              <option value="monday">Monday 8am</option>
            </select>
          </div>
          <div className="tb-group">
            <button onClick={() => ai.start('summary', accountId, threadId)}>Summarize</button>
            <button onClick={() => reply(true)}>Draft reply with AI</button>
          </div>
          <div className="tb-group tb-end">
            <IconButton name="trash" label="Move to Trash" className="danger" onClick={() => run(() => api.move(accountId, threadId, 'trash'))} />
            <IconButton name="spam" label="Report spam" className="danger" onClick={() => run(() => api.move(accountId, threadId, 'spam'))} />
          </div>
        </div>
        <h2>{msgs[0]?.subject || '(no subject)'}</h2>
        {(mine.length > 0 || last?.unsub) && (
          <div className="chip-row">
            {mine.map((l) => (
              <span key={l} className="label-chip">
                {l}
                <button aria-label={`Remove label ${l}`} title="Remove label" onClick={() => act(() => api.label(accountId, threadId, l, false))}>
                  <Icon name="x" />
                </button>
              </span>
            ))}
            {last?.unsub && (
              <button className="link" onClick={() => unsubscribe(last.id)}>
                Unsubscribe
              </button>
            )}
          </div>
        )}
      </div>
      {screener && last?.from_email && (
        <div className="info-bar">
          New sender <b>{last.from_email}</b>. Let their mail into your Inbox?
          <button className="primary" onClick={() => run(() => api.senderDecide(last.from_email!, 'allow'))}>
            Allow
          </button>
          <button onClick={() => run(() => api.senderDecide(last.from_email!, 'block'))}>Block</button>
        </div>
      )}
      {hasHtml && !loadImages && (
        <div className="info-bar">
          Remote images are blocked to stop tracking.
          <button className="link" onClick={() => setLoadImages(true)}>
            Load images
          </button>
          {sender && (
            <>
              <button
                className="link"
                onClick={() => api.allowImageSender(sender).then(() => setLoadImages(true)).catch((e) => onError(errorMessage(e)))}>
                Always load from {sender}
              </button>
            </>
          )}
        </div>
      )}
      {(ai.running || ai.text || ai.error) && (
        <div className="ai-box" aria-live="polite">
          {ai.text || (ai.running && 'Thinking…')}
          {ai.error && <div className="error">{ai.error}</div>}
        </div>
      )}
      {msgs.filter((m) => m.ics).map((m) => (
        <InviteCard key={m.id} id={m.id} onError={onError} />
      ))}
      {msgs.map((m) => (
        <div className="msg" key={m.id}>
          <div className="msg-head">
            <div className="msg-who">
              <b>{m.from_addr}</b>
              {m.to_addr && <span>to {m.to_addr}</span>}
            </div>
            <time dateTime={new Date(m.date).toISOString()}>{new Date(m.date).toLocaleString()}</time>
          </div>
          {m.attachments.length > 0 && (
            <div className="msg-attachments">
              {m.attachments.map((a, i) => (
                <button key={i} className="attach-chip" onClick={() => saveAttachment(m.id, i)}>
                  <Icon name="clip" /> {a.name} <span className="dim">{formatSize(a.size)}</span>
                </button>
              ))}
            </div>
          )}
          {m.html ? <MailFrame html={m.html} loadImages={loadImages} /> : <pre className="mail-text">{m.text}</pre>}
        </div>
      ))}
    </div>
  )
}
