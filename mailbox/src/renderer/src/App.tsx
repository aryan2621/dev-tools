import { useCallback, useEffect, useRef, useState } from 'react'
import type { Account, Draft, MessageRow, View } from '../../shared/mail'
import { api } from './api'
import { REPLY_EVENT, errorMessage, viewName } from './lib'
import Sidebar from './components/Sidebar'
import MessageList from './components/MessageList'
import Skeleton from './components/Skeleton'
import Reader from './components/Reader'
import Composer from './components/Composer'

type Selected = { accountId: number; threadId: string }
type ComposerState = { initial: Draft; aiThread?: Selected }
type Pending = { id: number; sendAt: number; draft: Draft; queuedAt: number }

const SCHEDULED_BAR_MS = 5000

export default function App(): React.JSX.Element {
  const [accounts, setAccounts] = useState<Account[]>([])
  const [filter, setFilter] = useState<number | null>(null)
  const [threads, setThreads] = useState<MessageRow[]>([])
  const [screenerCount, setScreenerCount] = useState(0)
  const [view, setView] = useState<View>('inbox')
  const [labels, setLabels] = useState<string[]>([])
  const [loading, setLoading] = useState(true)
  const [query, setQuery] = useState('')
  const [results, setResults] = useState<MessageRow[] | null>(null)
  const [searching, setSearching] = useState(false)
  const [selected, setSelected] = useState<Selected | null>(null)
  const [composer, setComposer] = useState<ComposerState | null>(null)
  const [composerKey, setComposerKey] = useState(0)
  const [pending, setPending] = useState<Pending | null>(null)
  const [now, setNow] = useState(Date.now())
  const [toast, setToast] = useState('')
  const [notice, setNotice] = useState('')
  const searchRef = useRef<HTMLInputElement>(null)
  const seq = useRef(0)

  const fail = useCallback((e: unknown) => setToast(errorMessage(e)), [])

  const load = useCallback(() => {
    const my = ++seq.current
    api.listAccounts().then(setAccounts).catch(fail)
    Promise.all([api.listThreads(filter, view), api.syncingAccounts(), api.screenerList(filter), api.labels(filter)])
      .then(([rows, syncing, unknown, names]) => {
        if (my !== seq.current) return
        setThreads(rows)
        setScreenerCount(unknown.length)
        setLabels(names)
        setLoading(!rows.length && syncing.some((id) => filter === null || id === filter))
      })
      .catch((e) => {
        if (my !== seq.current) return
        setLoading(false)
        fail(e)
      })
  }, [filter, view, fail])

  useEffect(() => {
    load()
    return api.onMailChanged(load)
  }, [load])

  const loadOlder = (): Promise<void> =>
    api
      .loadOlder(filter)
      .then((n) => {
        if (n === 0) setNotice('No more emails to fetch')
        load()
      })
      .catch(fail)

  useEffect(() => api.onToast(setToast), [])

  useEffect(() => {
    if (!toast) return
    const t = setTimeout(() => setToast(''), 6000)
    return () => clearTimeout(t)
  }, [toast])

  useEffect(() => {
    if (!notice) return
    const t = setTimeout(() => setNotice(''), 4000)
    return () => clearTimeout(t)
  }, [notice])

  useEffect(() => {
    const onKey = (e: KeyboardEvent): void => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        searchRef.current?.focus()
        return
      }
      const t = e.target as HTMLElement
      if (e.metaKey || e.ctrlKey || e.altKey || t.closest('input, textarea, select, [contenteditable]')) return
      if (t.closest('button, a') && ['Enter', 'Escape', ' ', 'ArrowUp', 'ArrowDown'].includes(e.key)) return
      if (composer || document.querySelector('dialog[open]')) return
      const list = results ?? threads
      const i = list.findIndex((r) => r.thread_id === selected?.threadId && r.account_id === selected.accountId)
      const row = list[i]
      const pick = (r: MessageRow | undefined): void => r && setSelected({ accountId: r.account_id, threadId: r.thread_id })
      const act = (fn: (r: MessageRow) => Promise<void>, close = false): void => {
        if (!row) return
        fn(row).then(() => close && setSelected(null)).catch(fail)
      }
      const keys: Record<string, () => void> = {
        j: () => pick(list[Math.min(i + 1, list.length - 1)]),
        ArrowDown: () => pick(list[Math.min(i + 1, list.length - 1)]),
        k: () => pick(list[Math.max(i - 1, 0)]),
        ArrowUp: () => pick(list[Math.max(i - 1, 0)]),
        Enter: () => pick(row ?? list[0]),
        e: () => act((r) => api.archive(r.account_id, r.thread_id), true),
        s: () => act((r) => api.star(r.account_id, r.thread_id, r.flagged !== 1)),
        '#': () => act((r) => api.move(r.account_id, r.thread_id, 'trash'), true),
        u: () => act((r) => api.setSeen(r.id, false)),
        r: () => window.dispatchEvent(new Event(REPLY_EVENT)),
        c: () => accounts.length && compose(),
        '/': () => searchRef.current?.focus(),
        Escape: () => setSelected(null)
      }
      if (!keys[e.key]) return
      e.preventDefault()
      keys[e.key]()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  })

  useEffect(() => {
    if (!pending) return
    const t = setInterval(() => {
      const n = Date.now()
      setNow(n)
      if (n >= pending.sendAt || n - pending.queuedAt > SCHEDULED_BAR_MS && pending.sendAt - n > 60000) setPending(null)
    }, 1000)
    return () => clearInterval(t)
  }, [pending])

  const clearSearch = (): void => {
    seq.current++
    setSearching(false)
    setQuery('')
    setResults(null)
  }

  const runSearch = async (): Promise<void> => {
    if (!query.trim()) return clearSearch()
    const my = ++seq.current
    setSearching(true)
    try {
      const found = await api.search(query.trim())
      if (my === seq.current) setResults(found)
    } catch (e) {
      if (my === seq.current) fail(e)
    } finally {
      if (my === seq.current) setSearching(false)
    }
  }

  const openComposer = (initial: Draft, aiThread?: Selected): void => {
    if (composer) {
      document.querySelector<HTMLElement>('.composer textarea')?.focus()
      setToast('Finish or discard the open draft first')
      return
    }
    setComposerKey((k) => k + 1)
    setComposer({ initial, aiThread })
  }

  const compose = (): void =>
    openComposer({ accountId: filter ?? accounts[0].id, to: '', subject: '', text: '' })

  const undo = async (): Promise<void> => {
    if (!pending) return
    const { id, draft } = pending
    setPending(null)
    try {
      if (await api.cancelSend(id)) openComposer(draft)
      else setToast('Too late, already sent')
    } catch (e) {
      fail(e)
    }
  }

  const canLoadOlder = view === 'inbox' || view === 'all' || view.startsWith('label:')
  const secs = pending ? Math.max(0, Math.ceil((pending.sendAt - now) / 1000)) : 0
  const scheduled = pending && pending.sendAt - now > 60000

  return (
    <div className="app">
      <Sidebar
        accounts={accounts}
        filter={filter}
        view={view}
        onView={(v) => {
          setView(v)
          setSelected(null)
          clearSearch()
        }}
        labels={labels}
        screenerCount={screenerCount}
        onFilter={(id) => {
          setFilter(id)
          setView((v) => (v === 'screener' ? 'inbox' : v))
          setSelected(null)
          clearSearch()
        }}
        onCompose={compose}
        onAccountsChanged={load}
        onError={setToast}
      />
      <section className="list-col">
        <div className="search-bar">
          <input
            ref={searchRef}
            value={query}
            type="search"
            aria-label="Search mail"
            placeholder="Search mail (⌘K)"
            onChange={(e) => {
              setQuery(e.target.value)
              if (!e.target.value) setResults(null)
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter') runSearch()
              if (e.key === 'Escape') clearSearch()
            }}
          />
        </div>
        <div className="list-head">
          <h1>{results ? `Results for “${query.trim()}”` : viewName(view)}</h1>
          {!results && (
            <button className="link" onClick={() => api.markAllRead(filter, view).catch(fail)}>
              Mark all read
            </button>
          )}
        </div>
        {searching || loading ? (
          <Skeleton count={8} className="message-list" />
        ) : (
          <MessageList
            rows={results ?? threads}
            labels={labels}
            onError={setToast}
            key={`${view}:${filter}`}
            selectedKey={selected && `${selected.accountId}:${selected.threadId}`}
            showAccount={filter === null && accounts.length > 1}
            onSelect={(r) =>
              view === 'drafts'
                ? api.draftOpen(r.id).then((d) => openComposer(d)).catch((e) => fail(e))
                : setSelected({ accountId: r.account_id, threadId: r.thread_id })
            }
            onLoadMore={results || !canLoadOlder ? undefined : loadOlder}
          />
        )}
      </section>
      <main className="pane">
        {selected ? (
          <Reader
            key={`${selected.accountId}:${selected.threadId}`}
            accountId={selected.accountId}
            threadId={selected.threadId}
            screener={view === 'screener' && !results}
            labels={labels}
            onReply={(draft, withAi) => openComposer(draft, withAi ? selected : undefined)}
            onClosed={() => setSelected(null)}
            onError={setToast}
          />
        ) : accounts.length ? (
          <div className="empty">Select a conversation</div>
        ) : (
          <div className="empty welcome">
            <h2>Welcome to Mailbox</h2>
            <p>Add a Gmail account with an app password to get started, using Add account in the sidebar.</p>
          </div>
        )}
      </main>
      {composer && (
        <Composer
          key={composerKey}
          accounts={accounts}
          initial={composer.initial}
          aiThread={composer.aiThread}
          onClose={() => setComposer(null)}
          onQueued={(r, draft) => {
            const n = Date.now()
            setNow(n)
            setPending({ ...r, draft, queuedAt: n })
          }}
          onError={setToast}
        />
      )}
      {pending && (
        <div className="undo-bar" role="status">
          {scheduled ? `Scheduled for ${new Date(pending.sendAt).toLocaleString()}` : `Sending in ${secs}s`}
          {' · '}
          <button onClick={undo}>{scheduled ? 'Cancel' : 'Undo'}</button>
        </div>
      )}
      {toast && (
        <div className="toast" role="alert" onClick={() => setToast('')}>
          {toast}
        </div>
      )}
      {notice && (
        <div className="notice" role="status" onClick={() => setNotice('')}>
          {notice}
        </div>
      )}
    </div>
  )
}
