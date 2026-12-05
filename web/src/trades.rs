//! Trades: an account's sent, incoming, completed and ended trades, read from
//! Roblox. Opening one shows its breakdown (loaded then, so the page doesn't
//! eat the bot's Roblox rate limit).

use std::collections::HashMap;

use leptos::prelude::*;
use leptos::task::spawn_local;
use gloo_net::http::Method;
use shared::{Account, TradeAction, TradeActionResult, TradeDetail, TradePage, TradeSide, TradeSummary};

use crate::ui::{ago, num, percent, signed, until, Avatar, People, Problem};
use crate::{api, Route, Store};

const KINDS: &[(&str, &str)] = &[
    ("outbound", "Sent"),
    ("inbound", "Incoming"),
    ("completed", "Completed"),
    ("inactive", "Ended"),
    // Incoming trades, opened straight to the counter maker
    ("inbound", "Counter back"),
];
const COUNTER_TAB: usize = 4;

#[component]
pub fn TradesPage(account: Option<String>) -> impl IntoView {
    let store = expect_context::<Store>();
    let accounts: RwSignal<Option<Vec<Account>>> = RwSignal::new(None);
    let kind = RwSignal::new(0usize);
    let pages: RwSignal<Vec<TradeSummary>> = RwSignal::new(Vec::new());
    let next: RwSignal<Option<String>> = RwSignal::new(None);
    let loading = RwSignal::new(false);
    let problem = RwSignal::new(None::<String>);
    let people = People::new();
    let selected = RwSignal::new(account.and_then(|a| a.parse::<u64>().ok()));
    // Opened breakdowns, owned by the page so they outlive the rows (the
    // list is rebuilt on every tab switch)
    let cache = Details(RwSignal::new(HashMap::new()));
    provide_context(cache);
    // Trades accepted or declined here: their new status
    let acted = Acted(RwSignal::new(HashMap::new()));
    provide_context(acted);
    // Incoming tabs: hide trades asking for items the account no longer has
    let hide_invalid = RwSignal::new(false);
    // The account's item copies (plain id -> copies), for hide_invalid
    let owned: RwSignal<Option<(u64, HashMap<String, u32>)>> = RwSignal::new(None);
    // "Decline losses": checking, then the losing trades waiting for a yes
    let losses: RwSignal<Option<Losses>> = RwSignal::new(None);
    let note = RwSignal::new(None::<String>);
    // "Load every profit": breakdowns one at a time, slowly (each is a
    // Roblox call the bot shares). Never on its own. A new list stops it.
    let run = StoredValue::new(0u32);
    let start = move || {
        let mine = run.get_value() + 1;
        run.set_value(mine);
        mine
    };
    let fill = move |account: u64, ids: Vec<u64>| {
        let mine = start();
        spawn_local(async move {
            load_all(cache, run, mine, account, ids, 1500).await;
        });
    };
    let refresh_owned = move |account: u64| {
        spawn_local(async move {
            match api::get::<HashMap<String, u32>>(&format!("/api/trades/{account}/owned")).await {
                Ok(map) => {
                    let _ = owned.try_set(Some((account, map)));
                }
                Err(e) => {
                    let _ = note.try_set(Some(format!("Couldn't load the inventory: {}", e.message)));
                    let _ = hide_invalid.try_set(false);
                }
            }
        });
    };
    let incoming_tab = move || matches!(kind.get_untracked(), 1 | COUNTER_TAB);

    let load = move |more: bool| {
        let Some(account) = selected.get_untracked() else { return };
        let (kind_name, _) = KINDS[kind.get_untracked()];
        let cursor = if more { next.get_untracked().unwrap_or_default() } else { String::new() };
        loading.set(true);
        problem.set(None);
        if !more {
            pages.set(Vec::new());
            next.set(None);
            losses.set(None);
            note.set(None);
        }
        if hide_invalid.get_untracked() && owned.with_untracked(|o| o.as_ref().map(|(a, _)| *a) != Some(account)) {
            refresh_owned(account);
        }
        spawn_local(async move {
            let url = format!("/api/trades/{account}?kind={kind_name}&cursor={cursor}");
            match api::get::<TradePage>(&url).await {
                Ok(page) => {
                    people.load(page.trades.iter().map(|t| t.partner.id).collect());
                    // Hiding invalid trades needs each one's items
                    if hide_invalid.get_untracked() && incoming_tab() {
                        let mut ids: Vec<u64> = if more { pages.get_untracked().iter().map(|t| t.id).collect() } else { Vec::new() };
                        ids.extend(page.trades.iter().map(|t| t.id));
                        fill(account, ids);
                    }

                    let _ = next.try_set(page.next);
                    let _ = pages.try_update(|p| {
                        if !more {
                            p.clear();
                        }
                        p.extend(page.trades);
                    });
                }
                Err(e) => {
                    let _ = problem.try_set(Some(e.message));
                }
            }
            let _ = loading.try_set(false);
        });
    };

    spawn_local(async move {
        if let Ok(list) = api::get::<Vec<Account>>("/api/accounts").await {
            if selected.get_untracked().is_none() {
                let _ = selected.try_set(list.first().map(|a| a.user_id));
            }
            people.load(list.iter().map(|a| a.user_id).collect());
            let _ = accounts.try_set(Some(list));
            load(false);
        }
    });

    view! {
        <div class="page wide">
            <header class="page-head">
                <h1>"Trades"</h1>
                <p class="lede">"Open a trade to see what's in it and how much it wins."</p>
            </header>

            <div class="picker-row">
                <div class="account-picker">
                    {move || accounts.get().unwrap_or_default().into_iter().map(|a| {
                        let id = a.user_id;
                        let name = a.username.clone();
                        view! {
                            <button class="account-chip" class:on=move || selected.get() == Some(id)
                                on:click=move |_| {
                                    selected.set(Some(id));
                                    store.go(Route::Trades(Some(id.to_string())));
                                    load(false);
                                }>
                                <Avatar url=people.get(id).and_then(|p| p.avatar) name=name.clone() size=28/>
                                <span>{name.clone()}</span>
                            </button>
                        }
                    }).collect_view()}
                </div>
                <div class="segmented">
                    {KINDS.iter().enumerate().map(|(i, (_, label))| view! {
                        <button type="button" class:on=move || kind.get() == i
                            on:click=move |_| { kind.set(i); load(false); }>{*label}</button>
                    }).collect_view()}
                </div>
            </div>

            {move || problem.get().map(|p| view! { <Problem message=p retry=Callback::new(move |_| load(false))/> })}
            <Show when=move || matches!(kind.get(), 1 | COUNTER_TAB)>
                <div class="load-profits inbound-tools">
                    <label class="check">
                        <input type="checkbox" prop:checked=move || hide_invalid.get()
                            on:change=move |ev| {
                                let on = event_target_checked(&ev);
                                hide_invalid.set(on);
                                let Some(account) = selected.get_untracked() else { return };
                                if on {
                                    refresh_owned(account);
                                    fill(account, pages.get_untracked().iter().map(|t| t.id).collect());
                                }
                            }/>
                        <span>"Hide invalid trades"</span>
                        <span class="muted small">" (they ask for items you don't have anymore)"</span>
                    </label>
                    <button class="btn danger small"
                        disabled=move || pages.with(Vec::is_empty) || losses.with(|l| l.is_some())
                        on:click=move |_| {
                            let Some(account) = selected.get_untracked() else { return };
                            let list = pages.get_untracked();
                            let ids: Vec<u64> = list.iter().filter(|t| trade_open(&t.status)).map(|t| t.id).collect();
                            losses.set(Some(Losses::Checking));
                            note.set(None);
                            let mine = start();
                            spawn_local(async move {
                                let finished = load_all(cache, run, mine, account, ids.clone(), 600).await;
                                if !finished {
                                    let _ = losses.try_set(None);
                                    if run.try_get_value() == Some(mine) {
                                        let _ = note.try_set(Some("Roblox is limiting requests: try again in a minute.".into()));
                                    }
                                    return;
                                }
                                let done = acted.0.try_get_untracked().unwrap_or_default();
                                let losing: Vec<u64> = cache.0.try_with_untracked(|d| {
                                    ids.iter()
                                        .filter(|id| !done.contains_key(id))
                                        .filter(|id| matches!(d.get(id), Some(Ok(t)) if trade_open(&t.status) && t.gain.overall < 0))
                                        .copied()
                                        .collect()
                                }).unwrap_or_default();
                                let _ = losses.try_set(Some(Losses::Found(losing)));
                            });
                        }>"Decline losses…"</button>
                </div>
                {move || losses.get().map(|l| match l {
                    Losses::Checking => view! {
                        <p class="muted small">"Loading each trade to find the losing ones…"</p>
                    }.into_any(),
                    Losses::Found(ids) if ids.is_empty() => view! {
                        <div class="confirm-bar">
                            <span>"No losing trades in this list."</span>
                            <button class="btn ghost small" on:click=move |_| losses.set(None)>"OK"</button>
                        </div>
                    }.into_any(),
                    Losses::Found(ids) => {
                        let count = ids.len();
                        view! {
                            <div class="confirm-bar">
                                <span>{format!("Decline {count} losing trade{} (Overall win below 0)?", if count == 1 { "" } else { "s" })}</span>
                                <button class="btn danger small" on:click=move |_| {
                                    let Some(account) = selected.get_untracked() else { return };
                                    let ids = ids.clone();
                                    losses.set(Some(Losses::Declining));
                                    spawn_local(async move {
                                        let message = match act(account, "decline", ids, acted, cache).await {
                                            Ok(r) => outcome("Declined", &r),
                                            Err(e) => e,
                                        };
                                        let _ = note.try_set(Some(message));
                                        let _ = losses.try_set(None);
                                    });
                                }>"Decline them"</button>
                                <button class="btn ghost small" on:click=move |_| losses.set(None)>"Cancel"</button>
                            </div>
                        }.into_any()
                    }
                    Losses::Declining => view! { <p class="muted small">"Declining…"</p> }.into_any(),
                })}
            </Show>
            {move || note.get().map(|n| view! { <p class="muted small">{n}</p> })}
            <div class="load-profits">
                <span class="muted small">"Profits the bot recorded when sending show right away. Others load when you open a trade, to keep Roblox calls low."</span>
                <button class="btn ghost small" disabled=move || pages.with(Vec::is_empty)
                    on:click=move |_| {
                        if let Some(account) = selected.get_untracked() {
                            fill(account, pages.get_untracked().iter().map(|t| t.id).collect());
                        }
                    }>"Load every profit (slow)"</button>
            </div>

            <div class="trade-list">
                {move || {
                    let list = pages.get();
                    if list.is_empty() && !loading.get() && problem.get().is_none() {
                        return view! { <p class="muted empty-line">"No trades here."</p> }.into_any();
                    }
                    let account = selected.get().unwrap_or(0);
                    let tab = kind.get();
                    let (counter, incoming) = (tab == COUNTER_TAB, tab == 1 || tab == COUNTER_TAB);
                    // Hidden: loaded trades asking for items we don't have
                    let hiding = incoming && hide_invalid.get();
                    let (list, hidden): (Vec<_>, Vec<_>) = if hiding {
                        let have = owned.get().filter(|(a, _)| *a == account).map(|(_, m)| m);
                        cache.0.with(|d| list.into_iter().partition(|t| match (d.get(&t.id), &have) {
                            (Some(Ok(detail)), Some(have)) => !missing_items(detail, have),
                            _ => true,
                        }))
                    } else {
                        (list, Vec::new())
                    };
                    let hidden = hidden.len();
                    view! {
                        {(hidden > 0).then(|| view! {
                            <p class="muted small">{format!("{hidden} invalid trade{} hidden.", if hidden == 1 { "" } else { "s" })}</p>
                        })}
                        {list.into_iter()
                            .map(|t| view! { <TradeRow trade=t account=account people=people counter=counter incoming=incoming/> })
                            .collect_view()}
                    }
                    .into_any()
                }}
            </div>
            <Show when=move || loading.get()>
                <p class="muted empty-line">"Loading…"</p>
            </Show>
            <Show when=move || next.get().is_some() && !loading.get()>
                <button class="btn" on:click=move |_| load(true)>"Load more"</button>
            </Show>
        </div>
    }
}

/// Breakdowns already loaded, shared across rows (and tab switches).
#[derive(Clone, Copy)]
struct Details(RwSignal<HashMap<u64, Result<TradeDetail, String>>>);

/// Trades accepted or declined on this page: trade id -> status now.
#[derive(Clone, Copy)]
struct Acted(RwSignal<HashMap<u64, String>>);

#[derive(Clone, Debug, PartialEq)]
enum Losses {
    Checking,
    Found(Vec<u64>),
    Declining,
}

/// Loads the breakdowns not loaded yet, `gap` ms apart. False when a newer
/// run took over or Roblox started limiting.
async fn load_all(cache: Details, run: StoredValue<u32>, mine: u32, account: u64, ids: Vec<u64>, gap: u32) -> bool {
    for id in ids {
        if run.try_get_value() != Some(mine) {
            return false;
        }
        if cache.0.try_with_untracked(|d| matches!(d.get(&id), Some(Ok(_)))).unwrap_or(true) {
            continue;
        }
        let result = api::get::<TradeDetail>(&format!("/api/trades/{account}/{id}")).await.map_err(|e| e.message);
        if result.as_ref().err().is_some_and(|e| e.contains("limiting")) {
            // Leave the rest for later (or for opening them)
            return false;
        }
        let _ = cache.0.try_update(|d| {
            d.insert(id, result);
        });
        // Slow, so the running bot keeps most of the Roblox limit
        gloo_timers::future::TimeoutFuture::new(gap).await;
    }
    true
}

/// The trade asks for more copies of an item than the account holds.
fn missing_items(detail: &TradeDetail, have: &HashMap<String, u32>) -> bool {
    let mut wanted: HashMap<&str, u32> = HashMap::new();
    for item in &detail.ours.items {
        *wanted.entry(item.id.as_str()).or_default() += 1;
    }
    wanted.into_iter().any(|(id, n)| have.get(id).copied().unwrap_or(0) < n)
}

/// Accepts or declines through the bot and remembers the new statuses.
/// (`cache` is passed in: there is no context inside spawn_local.)
async fn act(account: u64, action: &str, ids: Vec<u64>, acted: Acted, cache: Details) -> Result<TradeActionResult, String> {
    let mut request =
        TradeAction { action: action.into(), trade_ids: ids.clone(), traders: HashMap::new(), profits: HashMap::new() };
    let _ = cache.0.try_with_untracked(|d| {
        for id in &ids {
            if let Some(Ok(t)) = d.get(id) {
                request.traders.insert(id.to_string(), t.theirs.user.id);
                request.profits.insert(id.to_string(), t.gain.overall);
            }
        }
    });
    let result = api::send::<TradeActionResult>(Method::POST, &format!("/api/trades/{account}/action"), Some(&request))
        .await
        .map_err(|e| e.message)?;
    let _ = acted.0.try_update(|a| {
        for (id, status) in &result.done {
            if let Ok(id) = id.parse() {
                a.insert(id, status.clone());
            }
        }
    });
    Ok(result)
}

/// "Declined 4. 1 failed: ..."
fn outcome(verb: &str, result: &TradeActionResult) -> String {
    let mut text = format!("{verb} {}.", result.done.len());
    if let Some(why) = result.failed.values().next() {
        text.push_str(&format!(" {} failed: {why}", result.failed.len()));
    }
    text
}

fn details() -> Details {
    expect_context::<Details>()
}

#[component]
fn TradeRow(trade: TradeSummary, account: u64, people: People, counter: bool, incoming: bool) -> impl IntoView {
    let cache = details();
    let acted = expect_context::<Acted>();
    let partner_id = trade.partner.id;
    let sent_gain = trade.sent_gain;
    let id = trade.id;
    // "accept" waiting for a second click, or the action running
    let confirm = RwSignal::new(false);
    let working = RwSignal::new(false);
    let failed = RwSignal::new(None::<String>);
    let do_action = move |action: &'static str| {
        working.set(true);
        failed.set(None);
        spawn_local(async move {
            let result = act(account, action, vec![id], acted, cache).await;
            let _ = working.try_set(false);
            let _ = confirm.try_set(false);
            match result {
                Ok(r) => {
                    if let Some(why) = r.failed.values().next() {
                        let _ = failed.try_set(Some(why.clone()));
                    }
                }
                Err(e) => {
                    let _ = failed.try_set(Some(e));
                }
            }
        });
    };
    let open = RwSignal::new(false);
    // The counter maker, under the breakdown
    let countering = RwSignal::new(counter);
    let fetch = move || {
        cache.0.update(|d| {
            d.remove(&id);
        });
        spawn_local(async move {
            let result = api::get::<TradeDetail>(&format!("/api/trades/{account}/{id}")).await.map_err(|e| e.message);
            let _ = cache.0.try_update(|d| {
                d.insert(id, result);
            });
        });
    };
    let toggle = move |_| {
        open.update(|o| *o = !*o);
        if open.get_untracked() && cache.0.with_untracked(|d| !d.contains_key(&id)) {
            fetch();
        }
    };
    let partner = trade.partner.clone();
    let face = move || people.get(partner.id).and_then(|p| p.avatar);
    let original = trade.status.clone();
    let status = Signal::derive(move || acted.0.with(|a| a.get(&id).cloned()).unwrap_or_else(|| original.clone()));
    let when = match trade.status.as_str() {
        "Open" => format!("sent {} · ends {}", ago(trade.created), until(trade.expires)),
        _ => ago(trade.created),
    };

    view! {
        <article class="trade" class:open=move || open.get()>
            <button class="trade-head" on:click=toggle aria-expanded=move || open.get().to_string()>
                {
                    let name = trade.partner.name.clone();
                    move || view! { <Avatar url=face() name=name.clone() size=40/> }
                }
                <span class="trade-who">
                    <strong>{trade.partner.display.clone()}</strong>
                    <span class="muted">{format!("@{}", trade.partner.name)}</span>
                </span>
                <span class="trade-when muted">{when}</span>
                {move || cache.0.with(|d| match d.get(&id) {
                    Some(Ok(detail)) => {
                        let g = &detail.gain;
                        let base = detail.ours.totals.overall;
                        let pct = percent(g.overall, base);
                        view! {
                            <span class="row-gains">
                                <span class="gain" class:up={g.overall > 0} class:down={g.overall < 0}>{signed(g.overall)}</span>
                                <span class="muted small">{format!("{pct} · value {} · RAP {}", signed(g.value), signed(g.rap))}</span>
                            </span>
                        }.into_any()
                    }
                    _ => match sent_gain {
                        Some(g) => view! {
                            <span class="row-gains">
                                <span class="gain" class:up={g > 0} class:down={g < 0}>{signed(g)}</span>
                                <span class="muted small">"when sent"</span>
                            </span>
                        }.into_any(),
                        None => ().into_any(),
                    },
                })}
                {trade.counter.then(|| view! { <span class="pill counter" title="The bot sent this as a counter to their trade">"Our counter"</span> })}
                <span class=move || format!("pill {}", status_tone(&status.get()))>{move || status.get()}</span>
                <span class="chev" class:up=move || open.get()></span>
            </button>
            <Show when=move || open.get()>
                {move || cache.0.with(|d| match d.get(&id) {
                    None => view! { <p class="muted trade-body">"Loading the trade…"</p> }.into_any(),
                    Some(Err(e)) => view! {
                        <div class="trade-body"><Problem message=e.clone() retry=Callback::new(move |_| fetch())/></div>
                    }.into_any(),
                    Some(Ok(detail)) => {
                        let d = detail.clone();
                        view! {
                            <Breakdown detail=detail.clone()/>
                            {(incoming && trade_open(&d.status)).then(|| view! {
                                <Show when=move || trade_open(&status.get())>
                                <div class="trade-body trade-actions">
                                    <Show when=move || !confirm.get()
                                        fallback=move || view! {
                                            <span class="muted small">"Accept it? Items move right away."</span>
                                            <button class="btn primary" disabled=move || working.get()
                                                on:click=move |_| do_action("accept")>
                                                {move || if working.get() { "Accepting…" } else { "Yes, accept" }}
                                            </button>
                                            <button class="btn ghost" disabled=move || working.get()
                                                on:click=move |_| confirm.set(false)>"Cancel"</button>
                                        }>
                                        <button class="btn primary" disabled=move || working.get()
                                            on:click=move |_| confirm.set(true)>"Accept"</button>
                                        <button class="btn danger" disabled=move || working.get()
                                            on:click=move |_| do_action("decline")>
                                            {move || if working.get() { "Declining…" } else { "Decline" }}
                                        </button>
                                    </Show>
                                    {move || failed.get().map(|f| view! { <span class="field-error">{f}</span> })}
                                </div>
                                </Show>
                                <div class="trade-body">
                                    <Show when=move || !countering.get()>
                                        <button class="btn" on:click=move |_| countering.set(true)>"Counter this trade…"</button>
                                    </Show>
                                    <Show when=move || countering.get()>
                                        <crate::counter::Counter account=account trader=partner_id inbound=d.clone()/>
                                    </Show>
                                </div>
                            })}
                        }.into_any()
                    }
                })}
            </Show>
        </article>
    }
}

fn trade_open(status: &str) -> bool {
    matches!(status, "Open" | "")
}

fn status_tone(status: &str) -> &'static str {
    match status {
        "Open" => "wait",
        "Completed" => "on",
        "Declined" | "Expired" | "Countered" | "RejectedDueToError" => "off",
        _ => "off",
    }
}

#[component]
pub fn Breakdown(detail: TradeDetail) -> impl IntoView {
    let g = detail.gain.clone();
    let give = detail.ours.totals.clone();
    view! {
        <div class="trade-body">
            <div class="sides">
                <Side title="You give" side=detail.ours.clone()/>
                <div class="sides-mid">
                    <span class="gain" class:up={g.overall > 0} class:down={g.overall < 0}>{signed(g.overall)}</span>
                    <span class="muted small">{percent(g.overall, give.overall)}</span>
                    <span class="sides-arrow" aria-hidden="true"></span>
                </div>
                <Side title="You get" side=detail.theirs.clone()/>
            </div>
            <table class="gains">
                <thead><tr><th></th><th>"You give"</th><th>"You get"</th><th>"You win"</th></tr></thead>
                <tbody>
                    <GainRow label="Overall" hint="Rolimons value, or RAP" give=give.overall get=detail.theirs.totals.overall win=g.overall base=give.overall/>
                    <GainRow label="Value" hint="valued items only" give=give.value get=detail.theirs.totals.value win=g.value base=give.value/>
                    <GainRow label="RAP" hint="" give=give.rap get=detail.theirs.totals.rap win=g.rap base=give.rap/>
                    <GainRow label="Algorithm" hint="the bot's price" give=give.algo get=detail.theirs.totals.algo win=g.algo base=give.algo/>
                </tbody>
            </table>
            {(detail.ours.robux != 0 || detail.theirs.robux != 0).then(|| view! {
                <p class="muted small">{format!(
                    "Robux: you add {}, they add {}. Robux counts in everything but Value.",
                    num(detail.ours.robux), num(detail.theirs.robux)
                )}</p>
            })}
        </div>
    }
}

#[component]
fn Side(title: &'static str, side: TradeSide) -> impl IntoView {
    view! {
        <div class="side">
            <p class="side-title">{title}</p>
            <div class="side-items">
                {side.items.into_iter().map(|item| view! {
                    <div class="item-tile" class:projected=item.projected>
                        <crate::editors::Thumb url=item.thumb.clone()/>
                        <div class="item-tile-text">
                            <span class="item-tile-name">{item.name.clone()}</span>
                            // The Rolimons value up front; RAP items say so
                            {match item.rolimons_value {
                                Some(v) => view! {
                                    <span class="item-tile-value"><span class="item-tag value">"Value"</span>{num(v)}</span>
                                }.into_any(),
                                None => view! {
                                    <span class="item-tile-value"><span class="item-tag rap">"RAP item"</span>{num(item.rap)}</span>
                                }.into_any(),
                            }}
                            <span class="item-tile-note">
                                {item.rolimons_value.is_some().then(|| format!("RAP {}", num(item.rap)))}
                                {item.projected.then_some(" · projected")}
                            </span>
                        </div>
                    </div>
                }).collect_view()}
                {(side.robux > 0).then(|| view! {
                    <div class="item-tile robux"><span class="thumb robux-mark">"R$"</span>
                        <div class="item-tile-text"><span class="item-tile-name">"Robux"</span>
                        <span class="item-tile-value">{num(side.robux)}</span></div></div>
                })}
            </div>
            <div class="side-totals">
                <span><span class="muted">"Value "</span><strong>{num(side.totals.value)}</strong></span>
                <span><span class="muted">"Overall "</span><strong>{num(side.totals.overall)}</strong></span>
                <span><span class="muted">"RAP "</span><strong>{num(side.totals.rap)}</strong></span>
            </div>
        </div>
    }
}

#[component]
fn GainRow(label: &'static str, hint: &'static str, give: i64, get: i64, win: i64, base: i64) -> impl IntoView {
    let pct = (base > 0).then(|| win as f64 / base as f64 * 100.0);
    view! {
        <tr>
            <th scope="row">{label}{(!hint.is_empty()).then(|| view! { <span class="muted small">{format!(" {hint}")}</span> })}</th>
            <td>{num(give)}</td>
            <td>{num(get)}</td>
            <td class="win" class:up={win > 0} class:down={win < 0}>
                {signed(win)}
                {pct.map(|p| view! { <span class="pct">{format!(" ({p:+.1}%)")}</span> })}
            </td>
        </tr>
    }
}
