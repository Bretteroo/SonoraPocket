<?php
// SPDX-License-Identifier: AGPL-3.0-only

// The totals page: plain HTML with its charts drawn in place, no scripts, and
// nothing fetched from anywhere.
//
// Weeks are never added together, since the same players report again each
// week. Every number is of one week.
//
// The public view puts whatever fewer than five players share under Other,
// and leaves out the week under way: someone who loads the page again and
// again could otherwise see which totals rise together as one report comes in.

declare(strict_types=1);

/** The fewest players that a value in the public view stands for. */
const FEWEST = 5;
/** How many weeks and days the charts reach back. */
const WEEKS_SHOWN = 26;
const DAYS_SHOWN = 56;
/** Rows of a list shown before the rest is folded away. */
const ROWS_SHOWN = 10;
/** Weeks of installation shown before they are taken together by month. */
const GROUPS_SHOWN = 16;
/** The ranges a field of weeks is shown in: the fewest weeks of each before the week shown. */
const WEEKS_BEFORE = [1, 2, 3, 5, 9, 27];

final class Page
{
    private readonly array $app;
    private readonly string $under_way;
    private readonly string $full_week;
    /** The players that reported, by week. */
    private readonly array $reports;
    /** The week shown. */
    private readonly string $week;
    private readonly array $countries;

    public function __construct(
        private readonly Totals $totals,
        private readonly array $apps,
        private readonly string $id,
        private readonly bool $public,
        private readonly bool $has_public,
        private readonly int $now,
        ?string $week,
        private readonly ?string $by,
    ) {
        $this->app = $apps[$id];
        $this->under_way = week_at($now);
        $this->full_week = week_after($this->under_way, -1);
        $this->reports = array_column($totals->weekly($id, REPORTS), 2, 0);
        // The latest full week, or the one under way while it is the first
        // with any reports.
        $latest = !$public && !isset($this->reports[$this->full_week]) && isset($this->reports[$this->under_way]) ? $this->under_way : $this->full_week;
        $this->week = $week !== null && isset($this->reports[$week]) && $week <= ($public ? $this->full_week : $this->under_way) ? $week : $latest;
        $this->countries = require __DIR__ . '/country-names.php';
    }

    public function html(string $nonce): string
    {
        $name = h($this->app['name']);
        $style = file_get_contents(__DIR__ . '/page.css');
        $others = '';
        foreach (count($this->apps) > 1 ? $this->apps : [] as $id => $app) {
            $others .= $id === $this->id ? '<b>' . h($app['name']) . '</b> ' : '<a href="/' . h($id) . '">' . h($app['name']) . '</a> ';
        }
        return <<<HTML
            <!DOCTYPE html>
            <html lang="en-US">
            <head>
            <meta charset="utf-8">
            <meta name="viewport" content="width=device-width, initial-scale=1">
            <title>$name usage</title>
            <style nonce="$nonce">$style</style>
            </head>
            <body>
            <header><h1>$name usage</h1><nav>$others</nav></header>
            <main>
            {$this->headline()}
            {$this->week_details()}
            {$this->installations()}
            {$this->downloads()}
            </main>
            {$this->footer()}
            </body>
            </html>

            HTML;
    }

    private function headline(): string
    {
        $players = $this->reports[$this->full_week] ?? 0;
        $so_far = $this->reports[$this->under_way] ?? 0;
        $bars = [];
        $first = min(array_key_first($this->reports) ?? $this->under_way, week_after($this->under_way, -7));
        for ($week = max($first, week_after($this->under_way, 1 - WEEKS_SHOWN)); $week <= $this->under_way; $week = week_after($week)) {
            $count = $this->reports[$week] ?? 0;
            $open = $week === $this->under_way;
            $bars[] = [
                'name' => week_in_words($week),
                'mark' => gmdate('j', start_of_week($week)) <= 7 ? gmdate('M', start_of_week($week)) : '',
                'count' => $count,
                'open' => $open,
                'here' => $week === $this->week,
                'link' => $count > 0 && !($open && $this->public) ? $this->link(['week' => $week]) : null,
            ];
        }
        $figure = number_format($players);
        return <<<HTML
            <section>
            <p class="figure">$figure</p>
            <p class="says">{$this->players($players, false)} reported in the latest full week, {$this->in_words($this->full_week)}.</p>
            <p>The week under way isn't over. It has {$this->players($so_far)} so far.</p>
            <h2>Players that reported, by week</h2>
            {$this->columns($bars, 'Week', 'Players')}
            <p class="note">The same players report again each week, so weeks can't be added together. The dashed column is the week under way.</p>
            </section>
            HTML;
    }

    private function week_details(): string
    {
        $players = $this->reports[$this->week] ?? 0;
        $open = $this->week === $this->under_way ? ', which is not over' : '';
        $ways = [];
        foreach (['Earlier' => -1, 'Later' => 1] as $word => $step) {
            $weeks = array_filter(array_keys($this->reports), fn (string $w): bool => ($w <=> $this->week) === $step && ($w !== $this->under_way || !$this->public));
            if ($weeks !== []) {
                $ways[] = '<a href="' . h($this->link(['week' => $step < 0 ? max($weeks) : min($weeks)])) . "\">$word</a>";
            }
        }
        $html = "<section><h2>The week of {$this->in_words($this->week)}</h2><p>{$this->players($players)} reported$open. " . implode(' &middot; ', $ways) . '</p></section>';
        if ($players === 0) {
            return $html;
        }
        $html .= '<div class="fields">';
        foreach ($this->app['fields'] as $name => $field) {
            if (!isset($field['day'])) {
                $html .= $this->field($name, $field, $players);
            }
        }
        $html .= $this->field(COUNTRY, ['title' => 'Country', 'one of' => $this->countries], $players) . '</div>';
        if (!$this->public && ($refused = $this->totals->of($this->id, $this->week, REFUSED)) !== []) {
            $fields = [];
            foreach ($refused as $field => $count) {
                $fields[] = h($this->app['fields'][$field]['title'] ?? 'a field not known here') . ' ' . number_format($count);
            }
            $html .= '<section><h2>Refused</h2><p>Reports that were not counted this week, by the part at fault: ' . implode(', ', $fields) . '. If a new release caused it, upload the collector that goes with that release. Players try again the next day.</p></section>';
        }
        return $html;
    }

    /** One field's values in the week shown, as a list with bars. */
    private function field(string $name, array $field, int $players): string
    {
        $several = isset($field['any of']);
        $all = $this->totals->of($this->id, $this->week, $name);
        if (isset($field['number']) || isset($field['week'])) {
            $counts = $this->fold($this->in_ranges($field, $all));
        } else {
            $counts = $this->fold($all);
            arsort($counts);
        }
        // Numbers in their order, or else the largest first, and what stands
        // for no value of its own last.
        $last = array_flip([OTHER, LEFT_OUT]);
        $counts = array_diff_key($counts, $last) + array_intersect_key($counts, $last);
        $rows = [];
        foreach ($counts as $value => $count) {
            $value = (string) $value;
            $share = $players > 0 ? $count / $players : 0;
            // Players may use several of these, so the ones under Other do
            // not add up to a number of players.
            $said = $several && $value === OTHER ? ['', 'under ' . FEWEST . ' each'] : [bar($share), number_format($count), percent($share)];
            $rows[] = '<tr><th scope="row">' . h($this->value_name($field, $value)) . '</th>' . (count($said) === 3 ? "<td class=\"bar\">$said[0]</td><td>$said[1]</td><td>$said[2]</td>" : "<td></td><td colspan=\"2\">$said[1]</td>") . '</tr>';
        }
        $title = h($field['title']);
        $table = static fn (array $rows): string => '<table class="bars"><tbody>' . implode('', $rows) . '</tbody></table>';
        $html = $rows === [] ? '<p>None.</p>' : $table(array_slice($rows, 0, ROWS_SHOWN));
        if (count($rows) > ROWS_SHOWN) {
            $html .= '<details><summary>' . (count($rows) - ROWS_SHOWN) . ' more</summary>' . $table(array_slice($rows, ROWS_SHOWN)) . '</details>';
        }
        if ($several) {
            $html .= '<p class="note">A player can use more than one.</p>';
        }
        if (isset($field['week'])) {
            $html .= $this->back_again($all);
        }
        return "<section><h2>$title</h2>$html</section>";
    }

    /** How many of the players that reported the week before did so in the week shown. */
    private function back_again(array $counts): string
    {
        $week = week_after($this->week, -1);
        $before = $this->reports[$week] ?? 0;
        if ($before === 0) {
            return '';
        }
        // A player can believe it reported when nothing came of it.
        $again = min($before, $counts[$week] ?? 0);
        $said = $this->public && $again < FEWEST ? 'fewer than ' . FEWEST : number_format($again) . ' (' . percent($again / $before) . ')';
        $open = $this->week === $this->under_way ? ' so far' : '';
        return "<p class=\"note\">Of the {$this->players($before)} that reported the week before, $said reported again$open.</p>";
    }

    /** The lowest number of each range that a field's numbers are shown in. */
    private function ranges(array $field): array
    {
        return isset($field['week']) ? WEEKS_BEFORE : $field['ranges'] ?? range(...$field['number']);
    }

    /**
     * The counts of a field of numbers, or of weeks, by the lowest number of
     * the range that each is in. A week's number is how many weeks it was
     * before the one shown. What is no number comes last.
     */
    private function in_ranges(array $field, array $counts): array
    {
        $ranges = $this->ranges($field);
        $in = array_fill_keys([...$ranges, ...array_keys($field['or'] ?? [])], 0);
        foreach ($counts as $value => $count) {
            $value = (string) $value;
            $at = $value;
            if (!isset($field['or'][$value])) {
                $number = isset($field['week']) ? intdiv(start_of_week($this->week) - start_of_week($value), 7 * 86400) : (int) $value;
                $at = max([$ranges[0], ...array_filter($ranges, static fn (int $low): bool => $low <= $number)]);
            }
            $in[$at] += $count;
        }
        return array_filter($in);
    }

    private function range_name(array $field, int $low): string
    {
        $ranges = $this->ranges($field);
        $next = $ranges[array_search($low, $ranges, true) + 1] ?? null;
        $high = $next === null ? $field['number'][1] ?? null : $next - 1;
        $unit = $field['unit'] ?? '';
        $numbers = match (true) {
            $high === $low => "$low$unit",
            $next === null => "$low$unit or more",
            default => "$low to $high$unit",
        };
        return match (true) {
            !isset($field['week']) => $numbers,
            $low === 1 => 'The week before',
            default => "$numbers weeks before",
        };
    }

    private function value_name(array $field, string $value): string
    {
        return match (true) {
            $value === OTHER => 'Other',
            $value === LEFT_OUT => $field['left out'],
            isset($field['or'][$value]) => $field['or'][$value],
            isset($field['number']) || isset($field['week']) => $this->range_name($field, (int) $value),
            isset($field['yes or no']) => ucfirst($value),
            isset($field['one of']) || isset($field['any of']) => ($field['one of'] ?? $field['any of'])[$value] ?? 'Unknown',
            isset($field['names']) => $field['names'][$value] ?? ucwords(strtr($value, '-', ' ')),
            default => $value,
        };
    }

    /** What the days of installation tell: how many are new, and how many are still in use. */
    private function installations(): string
    {
        $name = array_find_key_of($this->app['fields'], 'day');
        if ($name === null) {
            return '';
        }
        // The players of each day in each week, up to the last week shown.
        $until = $this->public ? $this->full_week : $this->under_way;
        $weeks = [];
        foreach ($this->totals->weekly($this->id, $name) as [$week, $day, $count]) {
            if ($week <= $until) {
                $weeks[$week][$day] = $count;
            }
        }
        if ($weeks === []) {
            return '';
        }
        return $this->new_installations($weeks) . $this->still_reporting($weeks);
    }

    private function new_installations(array $weeks): string
    {
        // A player reports its day every week, so the most in any one week
        // is as many as are certain to be different players.
        $most = [];
        foreach ($weeks as $days) {
            unset($days['unknown']);
            foreach ($days as $day => $count) {
                $most[$day] = max($most[$day] ?? 0, $count);
            }
        }
        $shown = $this->fold($most);
        $hidden = $shown[OTHER] ?? 0;
        unset($shown[OTHER]);
        ksort($shown);
        $today = start_of_day(day_at($this->now));
        $bars = [];
        for ($back = DAYS_SHOWN - 1; $back >= 0; $back--) {
            $time = $today - $back * 86400;
            $bars[] = [
                'name' => gmdate('F j, Y', $time),
                'mark' => gmdate('N', $time) === '1' && intdiv($back, 7) % 2 === 1 ? gmdate('M j', $time) : '',
                'count' => $shown[day_at($time)] ?? 0,
            ];
        }
        $every = array_reverse(array_map(static fn (string $day, int $count): array => [gmdate('F j, Y', start_of_day($day)), number_format($count)], array_keys($shown), $shown));
        $other = $hidden > 0 ? '<p>Days with fewer than ' . FEWEST . ' are left out. Together they have ' . number_format($hidden) . '.</p>' : '';
        return <<<HTML
            <section>
            <h2>New installations, by date</h2>
            {$this->columns($bars, 'Day', 'Players', $every)}
            $other
            <p class="note">Each player reports the day it was installed. For each day this is the most of its players that reported in any one week, so none is counted twice. The real number can be a little higher.</p>
            </section>
            HTML;
    }

    private function still_reporting(array $weeks): string
    {
        $by_week = $this->grouped($weeks, 'week');
        if ($by_week === []) {
            return '';
        }
        $by = $this->by ?? (count($by_week) > GROUPS_SHOWN ? 'month' : 'week');
        $groups = $by === 'week' ? $by_week : $this->grouped($weeks, 'month');
        $few = $this->public ? array_filter($groups, static fn (array $g): bool => $g['most'] < FEWEST) : [];
        $groups = array_diff_key($groups, $few);
        $largest = max([1, ...array_column($groups, 'most')]);
        $rows = '';
        foreach ($groups as $group => ['most' => $most, 'now' => $still]) {
            $group = (string) $group;
            $name = $by === 'week' ? week_in_words($group) : gmdate('F Y', start_of_day("$group-01"));
            $hidden = $this->public && $still < FEWEST;
            $said = $hidden ? '<td colspan="2">under ' . FEWEST . ' of ' . number_format($most) . '</td>' : '<td>' . number_format($still) . ' of ' . number_format($most) . '</td><td>' . percent($still / $most) . '</td>';
            $rows .= '<tr><th scope="row">' . h($name) . '</th><td class="bar">' . bar($most / $largest, $hidden ? 0 : $still / $largest) . "</td>$said</tr>";
        }
        if ($few !== []) {
            $rows .= '<tr><th scope="row">Other</th><td></td><td colspan="2">under ' . FEWEST . ' each</td></tr>';
        }
        $unknown = $weeks[$this->full_week]['unknown'] ?? 0;
        $dayless = $unknown === 0 || ($this->public && $unknown < FEWEST) ? '' : " {$this->players($unknown)} of that week had no day to report, having been installed before the day was kept.";
        $choice = $by === 'week' ? '<b>By week</b> &middot; <a href="' . h($this->link(['by' => 'month'])) . '">by month</a>' : '<a href="' . h($this->link(['by' => 'week'])) . '">By week</a> &middot; <b>by month</b>';
        return <<<HTML
            <section>
            <h2>Still reporting, by when they were installed</h2>
            <p>$choice</p>
            <p class="key"><span class="has"></span> reported in the week of {$this->in_words($this->full_week)} <span class="had"></span> installed</p>
            <table class="bars"><tbody>$rows</tbody></table>
            <p class="note">Of the players installed in each $by, how many still report.$dayless</p>
            </section>
            HTML;
    }

    /**
     * The players by the week or month they were installed in, latest first:
     * the most of them that reported in any one week, and how many did in
     * the latest full week.
     */
    private function grouped(array $weeks, string $by): array
    {
        $groups = [];
        foreach ($weeks as $week => $days) {
            if ($week > $this->full_week) {
                break;
            }
            unset($days['unknown']);
            $here = [];
            foreach ($days as $day => $count) {
                $group = $by === 'week' ? week_at(start_of_day($day)) : substr($day, 0, 7);
                $here[$group] = ($here[$group] ?? 0) + $count;
            }
            foreach ($here as $group => $count) {
                $groups[$group] = ['most' => max($groups[$group]['most'] ?? 0, $count), 'now' => $week === $this->full_week ? $count : 0];
            }
        }
        krsort($groups);
        return $groups;
    }

    private function downloads(): string
    {
        $github = $this->app['github'] ?? null;
        $rows = $github === null ? [] : $this->totals->downloads($this->id);
        if ($rows === []) {
            return '';
        }
        $latest = end($rows)[0];
        $html = '';
        foreach (download_sums($github, $rows) as $model => $kinds) {
            $table = '';
            foreach (['install' => 'First-install packages', 'update' => 'Update packages'] as $kind => $title) {
                $sums = $kinds[$kind] ?? [];
                $week = rise($sums, day_at(start_of_day($latest) - 7 * 86400), $latest);
                $table .= "<tr><th scope=\"row\">$title</th><td>" . number_format(count_by($sums, $latest) ?? 0) . '</td><td>' . ($week === null ? 'not known yet' : number_format($week)) . '</td></tr>';
            }
            $bars = [];
            for ($week = week_after($this->under_way, 1 - WEEKS_SHOWN); $week <= $this->under_way; $week = week_after($week)) {
                $rise = rise($kinds['update'] ?? [], day_at(start_of_week($week)), day_at(start_of_week(week_after($week))));
                if ($rise !== null) {
                    $bars[] = [
                        'name' => week_in_words($week),
                        'mark' => gmdate('j', start_of_week($week)) <= 7 ? gmdate('M', start_of_week($week)) : '',
                        'count' => $rise,
                        'open' => $week === $this->under_way,
                    ];
                }
            }
            $name = h($this->value_name($this->app['fields']['model'] ?? ['one of' => []], (string) $model));
            $chart = $bars === [] ? '' : "<h3>Update packages fetched for the $name, by week</h3>" . $this->columns($bars, 'Week', 'Fetched');
            $html .= "<h3>$name</h3><table class=\"plain\"><thead><tr><td></td><th scope=\"col\">In all</th><th scope=\"col\">Last 7 days</th></tr></thead><tbody>$table</tbody></table>$chart";
        }
        $files = '';
        foreach (array_reverse(array_filter($rows, static fn (array $row): bool => $row[0] === $latest)) as [, $release, $file, $count]) {
            $files .= '<tr><th scope="row">' . h($file) . '</th><td>' . number_format($count) . '</td></tr>';
        }
        $day = gmdate('F j, Y', start_of_day($latest));
        return <<<HTML
            <section>
            <h2>Downloads from GitHub</h2>
            <p>As GitHub counted them on $day, for all players everywhere, whether or not they send reports.</p>
            $html
            <details><summary>Each file</summary><table class="plain"><tbody>$files</tbody></table></details>
            <p class="note">Each player looks for an update about once a week, and each look fetches a part of the newest update package. So the rise over a week is about the number of players in use.</p>
            </section>
            HTML;
    }

    private function footer(): string
    {
        $full = $this->public ? 'Values that fewer than ' . FEWEST . ' players share are under Other. <a href="' . h($this->link(['full' => '1'])) . '">All of it</a> needs the password.' : ($this->has_public ? 'This is the full page. The <a href="/' . h($this->id) . '">public one</a> hides what fewer than ' . FEWEST . ' players share.' : 'Only those with the password can see this page.');
        return <<<HTML
            <footer>
            <p>Days and weeks are in UTC, and weeks run from Monday to Sunday.</p>
            <p>The country is worked out from the address a report comes from, and the address isn't kept. <a href="https://db-ip.com">IP Geolocation by DB-IP</a></p>
            <p>$full</p>
            </footer>
            HTML;
    }

    /** In the public view, what fewer than five players share goes under Other. */
    private function fold(array $counts): array
    {
        if (!$this->public) {
            return $counts;
        }
        $shown = array_filter($counts, static fn (int $count, int|string $value): bool => $count >= FEWEST && $value !== OTHER, ARRAY_FILTER_USE_BOTH);
        $rest = array_sum($counts) - array_sum($shown);
        return $rest > 0 ? $shown + [OTHER => $rest] : $shown;
    }

    private function players(int $count, bool $number = true): string
    {
        return ($number ? number_format($count) . ' ' : '') . ($count === 1 ? 'player' : 'players');
    }

    private function in_words(string $week): string
    {
        return h(week_in_words($week));
    }

    /** This page, with something about it changed. */
    private function link(array $changes): string
    {
        $query = $changes + array_filter(['week' => $this->week === $this->full_week ? null : $this->week, 'by' => $this->by, 'full' => $this->has_public && !$this->public ? '1' : null]);
        return "/$this->id" . ($query === [] ? '' : '?' . http_build_query($query));
    }

    /** A chart with a column for each week or day, and the same as a table. */
    private function columns(array $bars, string $what, string $counted, ?array $every = null): string
    {
        $height = 150;
        $top = 12;
        [$step, $most] = scale(max(array_column($bars, 'count')));
        $y = static fn (float $count): float => round($top + ($height - $top) * (1 - $count / $most), 1);
        $ticks = '';
        $lines = '';
        for ($at = 0; $at <= $most; $at += $step) {
            $ticks .= "<text x=\"100%\" y=\"{$y($at)}\" dy=\"4\" text-anchor=\"end\">" . number_format($at) . '</text>';
            $lines .= "<line x1=\"0\" x2=\"100%\" y1=\"{$y($at)}\" y2=\"{$y($at)}\" class=\"" . ($at === 0 ? 'base' : 'grid') . '"/>';
        }
        $slot = 100 / count($bars);
        $drawn = '';
        $rows = [];
        foreach ($bars as $at => $bar) {
            $x = round($at * $slot, 3);
            $width = round($slot, 3);
            $name = h($bar['name']);
            $count = number_format($bar['count']);
            $open = $bar['open'] ?? false;
            $tall = $height - $y($bar['count']);
            // The foot of a column goes below the edge of its own small
            // picture, so that only its head is round.
            $column = $bar['count'] === 0 ? '' : ($open
                ? "<rect x=\"15%\" y=\"" . ($y($bar['count']) + 1) . "\" width=\"70%\" height=\"" . ($tall + 6) . '" rx="4" class="open"/>'
                : "<rect x=\"15%\" y=\"{$y($bar['count'])}\" width=\"70%\" height=\"" . ($tall + 6) . '" rx="4" class="column"/>');
            $column = '<title>' . "$name: $count" . ($open ? ' so far' : '') . "</title><rect width=\"100%\" height=\"100%\" class=\"touch\"/>$column";
            $column = "<svg x=\"$x%\" width=\"$width%\" height=\"$height\">$column</svg>";
            $drawn .= isset($bar['link']) ? '<a href="' . h($bar['link']) . "\">$column</a>" : $column;
            $middle = round($x + $slot / 2, 3);
            if ($bar['here'] ?? false) {
                $drawn .= "<line x1=\"$x%\" x2=\"" . round($x + $slot, 3) . "%\" y1=\"" . ($height + 2) . "\" y2=\"" . ($height + 2) . '" class="here"/>';
            }
            if ($bar['mark'] !== '') {
                $drawn .= "<text x=\"$middle%\" y=\"" . ($height + 18) . '" text-anchor="middle">' . h($bar['mark']) . '</text>';
            }
            $rows[] = [$bar['name'] . ($open ? ' (not over)' : ''), $count];
        }
        $whole = $height + 24;
        $table = '';
        foreach ($every ?? array_reverse($rows) as [$name, $count]) {
            $table .= '<tr><th scope="row">' . h($name) . "</th><td>$count</td></tr>";
        }
        return <<<HTML
            <div class="chart"><svg class="ticks" height="$whole" aria-hidden="true">$ticks</svg><svg class="plot" height="$whole" role="img" aria-label="$counted by $what, listed in the table below">$lines$drawn</svg></div>
            <details><summary>As a table</summary><table class="plain"><thead><tr><th scope="col">$what</th><th scope="col">$counted</th></tr></thead><tbody>$table</tbody></table></details>
            HTML;
    }
}

function h(string $text): string
{
    return htmlspecialchars($text, ENT_QUOTES | ENT_SUBSTITUTE, 'UTF-8');
}

/** The first key whose value has some entry. */
function array_find_key_of(array $fields, string $entry): ?string
{
    foreach ($fields as $name => $field) {
        if (isset($field[$entry])) {
            return $name;
        }
    }
    return null;
}

function percent(float $share): string
{
    return match (true) {
        $share > 0 && $share < 0.01 => 'under 1%',
        $share > 0.99 && $share < 1 => 'over 99%',
        default => round(100 * $share) . '%',
    };
}

/** A bar across, with a paler one behind it for the whole it is part of. */
function bar(float $length, ?float $part = null): string
{
    $draw = static function (float $length, string $class): string {
        $width = round(100 * min(1, $length), 2);
        // Round at its end only.
        return $width > 0 ? "<svg width=\"$width%\" height=\"12\"><rect width=\"100%\" height=\"12\" rx=\"4\" class=\"$class\"/><rect width=\"4\" height=\"12\" class=\"$class\"/></svg>" : '';
    };
    return '<svg width="100%" height="12" aria-hidden="true">' . $draw($length, $part === null ? 'column' : 'had') . ($part === null ? '' : $draw($part, 'column')) . '</svg>';
}

/** A round step for the lines across a chart, and the highest of them. */
function scale(int $most): array
{
    $step = 1;
    foreach ([1, 2, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10_000, 20_000, 50_000, 100_000, 200_000, 500_000, 1_000_000] as $step) {
        if ($most <= 5 * $step) {
            break;
        }
    }
    return [$step, max($step, (int) ceil($most / $step) * $step)];
}

/** December 14 to 20, 2026. */
function week_in_words(string $week): string
{
    $monday = start_of_week($week);
    $sunday = $monday + 6 * 86400;
    [$from, $to] = match (true) {
        gmdate('Y', $monday) !== gmdate('Y', $sunday) => ['F j, Y', 'F j, Y'],
        gmdate('n', $monday) !== gmdate('n', $sunday) => ['F j', 'F j, Y'],
        default => ['F j', 'j, Y'],
    };
    return gmdate($from, $monday) . ' to ' . gmdate($to, $sunday);
}
