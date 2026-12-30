/**
 * How often an open screen reads itself again. A person's own change shows at once (its mutation
 * reads the screen anew), so this is only for what agents and customers do meanwhile. Only a
 * screen where each second counts (a call going on, a job being watched, a customer waiting in
 * the inbox) asks more often.
 */
export const SCREEN_REFRESH_MS = 60_000;
