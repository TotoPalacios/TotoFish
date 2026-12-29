from __future__ import annotations

from collections import defaultdict
from typing import Any

from totofish.analysis.scoring import clamp_cp_for_acpl

NEGATIVE_GRADES = ("inaccuracy", "mistake", "missed_win", "blunder")

CLOCK_BUCKETS = (
    ("gt_3m", "> 3m"),
    ("1_3m", "1-3m"),
    ("30_60s", "30s-1m"),
    ("lt_30s", "< 30s"),
)

THINK_BUCKETS = (
    ("lt_3s", "< 3s"),
    ("3_15s", "3-15s"),
    ("15_45s", "15-45s"),
    ("gt_45s", "> 45s"),
)


def _clock_bucket(seconds: float) -> str:
    if seconds > 180:
        return "gt_3m"
    if seconds > 60:
        return "1_3m"
    if seconds >= 30:
        return "30_60s"
    return "lt_30s"


def _think_bucket(seconds: float) -> str:
    if seconds < 3:
        return "lt_3s"
    if seconds < 15:
        return "3_15s"
    if seconds <= 45:
        return "15_45s"
    return "gt_45s"


def _outcome_for_color(result: str, is_white: bool) -> str:
    if result == "1-0":
        return "win" if is_white else "loss"
    if result == "0-1":
        return "loss" if is_white else "win"
    if result == "1/2-1/2":
        return "draw"
    return "unknown"


def _mover_cp(cp: int | None, mate: int | None, is_white: bool) -> int:
    white_cp = clamp_cp_for_acpl(cp, mate)
    return white_cp if is_white else -white_cp


def compute_diagnostics(
    total_games: int,
    bundles: list[dict[str, Any]],
    player: str | None = None,
    color_filter: str | None = None,
) -> dict[str, Any]:
    """Aggregate whole-history opening bleed, time trouble, blown wins, and tactical motifs."""
    target = player.strip().lower() if player else None
    wins = 0
    draws = 0
    losses = 0
    white_accs: list[float] = []
    black_accs: list[float] = []
    white_acpls: list[float] = []
    black_acpls: list[float] = []
    grade_counts: dict[str, int] = defaultdict(int)
    player_blunders = 0

    opening_stats: dict[tuple[str, str, str], dict[str, Any]] = {}
    clock_stats: dict[str, dict[str, Any]] = {
        k: {"key": k, "label": lbl, "moves": 0, "blunders": 0, "mistakes": 0, "win_losses": []}
        for k, lbl in CLOCK_BUCKETS
    }
    think_stats: dict[str, dict[str, Any]] = {
        k: {"key": k, "label": lbl, "moves": 0, "blunders": 0, "win_losses": []}
        for k, lbl in THINK_BUCKETS
    }
    worst_time_trouble: list[dict[str, Any]] = []
    blown_wins: list[dict[str, Any]] = []
    theme_stats: dict[str, dict[str, Any]] = {}

    for bundle in bundles:
        game = bundle["game"]
        review = bundle["review"]
        moves: list[dict[str, Any]] = bundle["moves"]
        if not moves:
            continue

        white_name = game["white_player"]
        black_name = game["black_player"]
        if target:
            if white_name.lower() == target:
                colors = ["white"]
            elif black_name.lower() == target:
                colors = ["black"]
            else:
                continue
        else:
            colors = ["white", "black"]

        if color_filter in ("white", "black"):
            colors = [c for c in colors if c == color_filter]
            if not colors:
                continue

        if review.get("white_accuracy") is not None:
            white_accs.append(float(review["white_accuracy"]))
        if review.get("black_accuracy") is not None:
            black_accs.append(float(review["black_accuracy"]))
        if review.get("white_acpl") is not None:
            white_acpls.append(float(review["white_acpl"]))
        if review.get("black_acpl") is not None:
            black_acpls.append(float(review["black_acpl"]))

        for side in colors:
            is_white = side == "white"
            outcome = _outcome_for_color(game["result"], is_white)
            if target or len(colors) == 1:
                if outcome == "win":
                    wins += 1
                elif outcome == "draw":
                    draws += 1
                elif outcome == "loss":
                    losses += 1

            side_moves = [m for m in moves if m["color"] == side]
            if not side_moves:
                continue

            for m in side_moves:
                cls = m["classification"]
                grade_counts[cls] += 1
                if cls == "blunder":
                    player_blunders += 1

                wl = float(m.get("win_loss") or 0.0)
                clk = m.get("clock_seconds")
                if clk is not None and cls != "book":
                    cb = clock_stats[_clock_bucket(float(clk))]
                    cb["moves"] += 1
                    cb["win_losses"].append(wl)
                    if cls == "blunder":
                        cb["blunders"] += 1
                    elif cls in ("mistake", "missed_win"):
                        cb["mistakes"] += 1
                    if float(clk) < 60 and cls in ("blunder", "mistake", "missed_win"):
                        worst_time_trouble.append({
                            "game_id": game["id"],
                            "ply": m["ply"],
                            "move_number": m["move_number"],
                            "color": side,
                            "san": m["san"],
                            "classification": cls,
                            "clock_seconds": round(float(clk), 1),
                            "win_loss": round(wl, 1),
                            "headline": m["headline"],
                            "opponent": black_name if is_white else white_name,
                            "fen_before": m["fen_before"],
                        })

                spent = m.get("time_spent_seconds")
                if spent is not None and cls != "book":
                    tb = think_stats[_think_bucket(float(spent))]
                    tb["moves"] += 1
                    tb["win_losses"].append(wl)
                    if cls == "blunder":
                        tb["blunders"] += 1

                if cls in NEGATIVE_GRADES:
                    tags = m.get("tactical_tags") or []
                    for tag in tags:
                        t_entry = theme_stats.setdefault(tag, {
                            "tag": tag,
                            "count": 0,
                            "blunder_count": 0,
                            "win_losses": [],
                            "examples": [],
                        })
                        t_entry["count"] += 1
                        if cls == "blunder":
                            t_entry["blunder_count"] += 1
                        t_entry["win_losses"].append(wl)
                        if len(t_entry["examples"]) < 3:
                            t_entry["examples"].append({
                                "game_id": game["id"],
                                "ply": m["ply"],
                                "move_number": m["move_number"],
                                "color": side,
                                "san": m["san"],
                                "classification": cls,
                                "win_loss": round(wl, 1),
                                "headline": m["headline"],
                                "opponent": black_name if is_white else white_name,
                            })

            # opening eval bleed sampled just after book exit or ply 10
            eco = review.get("eco") or game.get("eco") or "???"
            opening_name = review.get("opening_name") or game.get("opening_name") or "Unknown Opening"
            exit_ply = min(max(int(review.get("book_ply") or 0), 10), len(moves))
            exit_move = moves[exit_ply - 1]
            exit_cp = _mover_cp(exit_move.get("eval_after_cp"), exit_move.get("mate_after"), is_white)
            exit_win = float(exit_move.get("win_pct_after") or 50.0)
            if exit_move["color"] != side:
                exit_win = 100.0 - exit_win

            okey = (eco, opening_name, side)
            o_entry = opening_stats.setdefault(okey, {
                "eco": eco,
                "opening_name": opening_name,
                "color": side,
                "games": 0,
                "wins": 0,
                "draws": 0,
                "losses": 0,
                "accs": [],
                "exit_cps": [],
                "exit_wins": [],
                "blunders": 0,
                "non_book_moves": 0,
            })
            o_entry["games"] += 1
            if outcome == "win":
                o_entry["wins"] += 1
            elif outcome == "draw":
                o_entry["draws"] += 1
            elif outcome == "loss":
                o_entry["losses"] += 1
            side_acc = review.get("white_accuracy") if is_white else review.get("black_accuracy")
            if side_acc is not None:
                o_entry["accs"].append(float(side_acc))
            o_entry["exit_cps"].append(exit_cp)
            o_entry["exit_wins"].append(exit_win)
            o_entry["blunders"] += sum(1 for m in side_moves if m["classification"] == "blunder")
            o_entry["non_book_moves"] += sum(1 for m in side_moves if m["classification"] != "book")

            # blown winning positions: player hit >= 80% win chance then drew or lost
            if outcome in ("draw", "loss"):
                peak_move = max(side_moves, key=lambda m: float(m.get("win_pct_before") or 0.0))
                peak_win = float(peak_move.get("win_pct_before") or 0.0)
                if peak_win >= 80.0:
                    slip = max(side_moves, key=lambda m: float(m.get("win_loss") or 0.0))
                    blown_wins.append({
                        "game_id": game["id"],
                        "opponent": black_name if is_white else white_name,
                        "color": side,
                        "result": game["result"],
                        "outcome": outcome,
                        "opening_name": opening_name,
                        "peak_ply": peak_move["ply"],
                        "peak_win_pct": round(peak_win, 1),
                        "peak_eval_cp": peak_move.get("eval_before_cp"),
                        "peak_mate": peak_move.get("mate_before"),
                        "slip_ply": slip["ply"],
                        "slip_san": slip["san"],
                        "slip_win_loss": round(float(slip.get("win_loss") or 0.0), 1),
                        "slip_headline": slip["headline"],
                        "fen_at_peak": peak_move["fen_before"],
                        "played_at": game.get("played_at"),
                    })

    reviewed_games = len(bundles)
    denom_games = max(1, reviewed_games)
    avg = lambda vals: round(sum(vals) / len(vals), 1) if vals else 0.0

    opening_bleed = []
    for entry in opening_stats.values():
        nb = max(1, entry["non_book_moves"])
        opening_bleed.append({
            "eco": entry["eco"],
            "opening_name": entry["opening_name"],
            "color": entry["color"],
            "games": entry["games"],
            "wins": entry["wins"],
            "draws": entry["draws"],
            "losses": entry["losses"],
            "avg_accuracy": avg(entry["accs"]),
            "avg_eval_cp_at_exit": avg(entry["exit_cps"]),
            "avg_win_pct_at_exit": avg(entry["exit_wins"]),
            "blunder_rate_pct": round(entry["blunders"] / nb * 100.0, 1),
        })
    opening_bleed.sort(key=lambda r: (r["avg_eval_cp_at_exit"], -r["games"]))

    clock_out = []
    for k, _ in CLOCK_BUCKETS:
        b = clock_stats[k]
        cnt = max(1, b["moves"])
        clock_out.append({
            "key": b["key"],
            "label": b["label"],
            "moves": b["moves"],
            "blunders": b["blunders"],
            "mistakes": b["mistakes"],
            "blunder_rate_pct": round(b["blunders"] / cnt * 100.0, 1) if b["moves"] else 0.0,
            "avg_win_loss": avg(b["win_losses"]),
        })

    think_out = []
    for k, _ in THINK_BUCKETS:
        b = think_stats[k]
        cnt = max(1, b["moves"])
        think_out.append({
            "key": b["key"],
            "label": b["label"],
            "moves": b["moves"],
            "blunders": b["blunders"],
            "blunder_rate_pct": round(b["blunders"] / cnt * 100.0, 1) if b["moves"] else 0.0,
            "avg_win_loss": avg(b["win_losses"]),
        })

    themes_out = []
    for entry in theme_stats.values():
        themes_out.append({
            "tag": entry["tag"],
            "count": entry["count"],
            "blunder_count": entry["blunder_count"],
            "avg_win_loss": avg(entry["win_losses"]),
            "examples": entry["examples"],
        })
    themes_out.sort(key=lambda t: (-t["count"], -t["avg_win_loss"]))

    worst_time_trouble.sort(key=lambda m: (-m["win_loss"], m["clock_seconds"]))
    blown_wins.sort(key=lambda b: (-b["peak_win_pct"], -b["slip_win_loss"]))

    phase_acc: dict[str, dict[str, list[float]]] = {
        "white": {"opening": [], "middlegame": [], "endgame": []},
        "black": {"opening": [], "middlegame": [], "endgame": []},
    }
    for bundle in bundles:
        pa = ((bundle["review"].get("summary") or {}).get("phase_accuracy")) or {}
        for side_key in ("white", "black"):
            side_pa = pa.get(side_key) or {}
            for phase_key in ("opening", "middlegame", "endgame"):
                val = side_pa.get(phase_key)
                if val is not None:
                    phase_acc[side_key][phase_key].append(float(val))

    phase_summary = {
        side_key: {
            phase_key: (round(sum(vals) / len(vals), 1) if vals else None)
            for phase_key, vals in phases.items()
        }
        for side_key, phases in phase_acc.items()
    }

    return {
        "overview": {
            "total_games": total_games,
            "reviewed_games": reviewed_games,
            "unreviewed_games": max(0, total_games - reviewed_games),
            "wins": wins,
            "draws": draws,
            "losses": losses,
            "white_accuracy": avg(white_accs),
            "black_accuracy": avg(black_accs),
            "white_acpl": avg(white_acpls),
            "black_acpl": avg(black_acpls),
            "avg_blunders_per_game": round(player_blunders / denom_games, 2) if reviewed_games else 0.0,
            "grade_counts": dict(grade_counts),
        },
        "phase_accuracy": phase_summary,
        "opening_bleed": opening_bleed[:25],
        "time_trouble": {
            "clock_buckets": clock_out,
            "think_buckets": think_out,
            "worst_moves": worst_time_trouble[:8],
        },
        "blown_wins": blown_wins[:15],
        "tactical_themes": themes_out[:12],
    }


def summarize_woodpecker_groups(cycles: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Group Woodpecker cycles by set name and compute cycle-over-cycle speedup."""
    grouped: dict[str, list[dict[str, Any]]] = defaultdict(list)
    for c in cycles:
        grouped[c["name"]].append(c)

    out: list[dict[str, Any]] = []
    for name, items in grouped.items():
        ordered = sorted(items, key=lambda c: int(c["cycle_number"]))
        baseline_spp: float | None = None
        rows = []
        for c in ordered:
            attempts = int(c["solved_count"]) + int(c["failed_count"])
            acc = round(int(c["solved_count"]) / attempts * 100.0, 1) if attempts > 0 else 0.0
            spp = round((int(c["total_elapsed_ms"]) / 1000.0) / attempts, 1) if attempts > 0 else 0.0
            if baseline_spp is None and spp > 0:
                baseline_spp = spp
            speedup = (
                round((baseline_spp - spp) / baseline_spp * 100.0, 1)
                if baseline_spp and spp > 0 and baseline_spp != spp
                else 0.0
            )
            rows.append({
                "id": c["id"],
                "cycle_number": c["cycle_number"],
                "status": c["status"],
                "attempts": attempts,
                "total_puzzles": len(c.get("drill_ids") or []),
                "accuracy_pct": acc,
                "total_elapsed_ms": int(c["total_elapsed_ms"]),
                "sec_per_puzzle": spp,
                "speedup_pct": speedup,
            })
        out.append({
            "name": name,
            "theme_tag": ordered[0].get("theme_tag"),
            "cycles": rows,
        })
    return out
