import {reactive} from 'vue'

// Cross-layer card visibility. Shared mode shows every card on every desktop;
// per-monitor mode assigns each card to one monitor key (default primary).
export type CardScopeMode = 'shared' | 'per_monitor'
type CardScopeState = {
  independent: boolean
  current: string
  primary: string
  monitors: string[]
  owners: Record<string, string>
}
const state = reactive<CardScopeState>({
  independent: false,
  current: '',
  primary: '',
  monitors: [],
  owners: {},
})

export function setCardScope(next: Partial<CardScopeState>) {
  if (next.independent !== undefined) state.independent = next.independent
  if (next.current !== undefined) state.current = next.current
  if (next.primary !== undefined) state.primary = next.primary
  if (next.monitors !== undefined) state.monitors = next.monitors
  if (next.owners !== undefined) state.owners = next.owners
}

export function getCardScopeState() {
  return state
}

export function cardOwnerKey(cardId: string) {
  const owner = state.owners[cardId]
  // A monitor that was unplugged (or a removed card) falls back to primary so
  // the card never disappears on every remaining desktop.
  if (owner && (!state.monitors.length || state.monitors.includes(owner))) return owner
  return state.primary || ''
}

export function isCardVisible(cardId: string) {
  if (!state.independent) return true
  const current = state.current
  if (!current) return true
  return cardOwnerKey(cardId) === current
}

export function isPrimaryCardScope() {
  if (!state.independent || !state.current) return true
  return !state.primary || state.current === state.primary
}

// Shared desktop cards on a secondary screen keep a local, per-monitor layout
// so clamping to a smaller work area never rewrites the primary layout.
export function isSharedSecondaryScope() {
  return !state.independent && !!state.primary && !!state.current && state.current !== state.primary
}
