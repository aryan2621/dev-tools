import { useState } from 'react'
import type { MessageRow } from '../../../shared/mail'
import { api } from '../api'
import { errorMessage, userLabels } from '../lib'
import Icon, { IconButton } from './Icon'

type Props = {
  rows: MessageRow[]
  selectedKey: string | null
  showAccount: boolean
  labels: string[]
  onSelect: (row: MessageRow) => void
  onLoadMore?: () => Promise<void>
  onError: (msg: string) => void
}

export const rowKey = (r: MessageRow): string => `${r.account_id}:${r.thread_id}`

function senderName(from: string): string {
  return from.replace(/<[^>]*>/, '').replace(/"/g, '').trim() || from
}

function formatDate(ms: number): string {
  const d = new Date(ms)
  return d.toDateString() === new Date().toDateString()
    ? d.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })
    : d.toLocaleDateString([], { month: 'short', day: 'numeric' })
}

export default function MessageList({
  rows,
  selectedKey,
  showAccount,
  labels,
  onSelect,
  onLoadMore,
  onError
}: Props): React.JSX.Element {
  const [loadingMore, setLoadingMore] = useState(false)
  const [checked, setChecked] = useState<Set<string>>(new Set())
  const [anchor, setAnchor] = useState<number | null>(null)

  const click = (r: MessageRow, i: number, e: React.MouseEvent): void => {
    if (e.shiftKey && anchor !== null) {
      const [a, b] = [Math.min(anchor, i), Math.max(anchor, i)]
      setChecked(new Set(rows.slice(a, b + 1).map(rowKey)))
    } else if (e.metaKey || e.ctrlKey) {
      setChecked((c) => {
        const next = new Set(c)
        if (!next.delete(rowKey(r))) next.add(rowKey(r))
        return next
      })
      setAnchor(i)
    } else {
      setChecked(new Set())
      setAnchor(i)
      onSelect(r)
    }
  }

  const bulk = async (fn: (r: MessageRow) => Promise<void>): Promise<void> => {
    try {
      for (const r of rows.filter((x) => checked.has(rowKey(x)))) await fn(r)
      setChecked(new Set())
    } catch (e) {
      onError(errorMessage(e))
    }
  }

  const loadMore = (): void => {
    setLoadingMore(true)
    onLoadMore?.().finally(() => setLoadingMore(false))
  }
  return (
    <ul className="message-list" aria-label="Conversations">
      {!rows.length && <li className="empty">Nothing here yet</li>}
      {checked.size > 1 && (
        <li className="bulk-bar" role="toolbar" aria-label="Selected conversations">
          <b>{checked.size} selected</b>
          <IconButton name="archive" label="Archive" onClick={() => bulk((r) => api.archive(r.account_id, r.thread_id))} />
          <IconButton name="mailOpen" label="Mark read" onClick={() => bulk((r) => api.setSeen(r.id, true))} />
          <IconButton name="mail" label="Mark unread" onClick={() => bulk((r) => api.setSeen(r.id, false))} />
          <IconButton name="star" label="Star" onClick={() => bulk((r) => api.star(r.account_id, r.thread_id, true))} />
          <select
            aria-label="Add label"
            value=""
            onChange={(e) => bulk((r) => api.label(r.account_id, r.thread_id, e.target.value, true))}
          >
            <option value="" disabled>
              Label…
            </option>
            {labels.map((l) => (
              <option key={l}>{l}</option>
            ))}
          </select>
          <IconButton name="trash" label="Move to Trash" className="danger" onClick={() => bulk((r) => api.move(r.account_id, r.thread_id, 'trash'))} />
          <button className="link" onClick={() => setChecked(new Set())}>
            Clear
          </button>
        </li>
      )}
      {rows.map((r, i) => (
        <li
          key={rowKey(r)}
          className={`row${rowKey(r) === selectedKey ? ' selected' : ''}${r.seen === 0 ? ' unread' : ''}${checked.has(rowKey(r)) ? ' checked' : ''}`}
          aria-selected={rowKey(r) === selectedKey}
          onClick={(e) => click(r, i, e)}
        >
          <div className="row-top">
            {r.seen === 0 && <span className="unread-dot" aria-label="unread" />}
            <span className="row-from">{senderName(r.from_addr)}</span>
            {r.pinned === 1 && (
              <span className="row-flag" aria-label="pinned">
                <Icon name="pin" filled />
              </span>
            )}
            {r.flagged === 1 && (
              <span className="row-flag star" aria-label="starred">
                <Icon name="star" filled />
              </span>
            )}
            {(r.cnt ?? 1) > 1 && <span className="row-cnt">{r.cnt}</span>}
            <span className="row-date">{formatDate(r.date)}</span>
          </div>
          <div className="row-subject">{r.subject}</div>
          <div className="row-snippet">
            {r.has_attach === 1 && (
              <span className="row-attach" aria-label="has attachment">
                <Icon name="clip" />
              </span>
            )}
            {userLabels(r.labels).map((l) => (
              <span key={l} className="label-chip">
                {l}
              </span>
            ))}
            {r.snippet}
          </div>
          {showAccount && <div className="row-account">{r.account_email}</div>}
        </li>
      ))}
      {onLoadMore && (
        <li className="load-more">
          <button onClick={loadMore} disabled={loadingMore}>
            {loadingMore ? <span className="spinner inline" role="status" aria-label="Loading" /> : 'Load older mail'}
          </button>
        </li>
      )}
    </ul>
  )
}
