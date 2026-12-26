<?php
// SPDX-License-Identifier: AGPL-3.0-only

// How often each file of an app's releases has been downloaded, by GitHub's
// own counters. They are kept once a day, since GitHub tells only how they
// stand now.
//
// A player looks for an update about once a week, and each look fetches a
// piece of the newest release's update package, which GitHub counts as a
// download. So the rise of the update packages' count over a week is about
// the number of players in use, whether or not they send reports. Fetches from
// one address within some minutes count as one, and an update that is
// installed later than that after it was found counts again.

declare(strict_types=1);

/**
 * GitHub's counts as they stand: rows of a release, a file, and its count,
 * for the files the app's definition names. `$get` gives the body of a URL,
 * asked for with some headers.
 */
function github_downloads(array $github, string $token, callable $get): array
{
    $headers = ['Accept: application/vnd.github+json', 'X-GitHub-Api-Version: 2022-11-28'];
    if ($token !== '') {
        $headers[] = "Authorization: Bearer $token";
    }
    $rows = [];
    for ($page = 1, $more = true; $more; $page++) {
        $releases = json_decode($get("https://api.github.com/repos/{$github['repository']}/releases?per_page=100&page=$page", $headers), true);
        if (!is_array($releases) || !array_is_list($releases)) {
            throw new Trouble('GitHub did not answer with a list of releases');
        }
        foreach ($releases as $release) {
            foreach ($release['assets'] ?? [] as $file) {
                if (kind_of($github, (string) $file['name']) !== null) {
                    $rows[] = [(string) $release['tag_name'], (string) $file['name'], (int) $file['download_count']];
                }
            }
        }
        $more = count($releases) === 100;
    }
    return $rows;
}

/** The model a file is for, and whether it installs or updates. Null for a file of no interest. */
function kind_of(array $github, string $file): ?array
{
    foreach (['update', 'install'] as $kind) {
        if (preg_match("~^(?:{$github[$kind]})$~Di", $file, $part) === 1) {
            return [strtolower($part['model']), $kind];
        }
    }
    return null;
}

/**
 * All releases' files together: for each model and kind, the count on each
 * day it was kept, oldest first. A file that is gone from GitHub keeps its
 * last count.
 */
function download_sums(array $github, array $rows): array
{
    $days = [];
    foreach ($rows as [$day, $release, $file, $count]) {
        $days[$day]["$release/$file"] = [kind_of($github, $file), $count];
    }
    $last = [];
    $sums = [];
    foreach ($days as $day => $files) {
        $last = $files + $last;
        foreach ($last as [$kind, $count]) {
            if ($kind !== null) {
                [$model, $what] = $kind;
                $sums[$model][$what][$day] = ($sums[$model][$what][$day] ?? 0) + $count;
            }
        }
    }
    return $sums;
}

/** The count at the start of a day: the last one kept on it or before it. Null if there is none. */
function count_by(array $sums, string $day): ?int
{
    $count = null;
    foreach ($sums as $at => $sum) {
        if ($at > $day) {
            break;
        }
        $count = $sum;
    }
    return $count;
}

/** How much a count rose from one day to another, or null if nothing was kept by the first. */
function rise(array $sums, string $from, string $to): ?int
{
    $before = count_by($sums, $from);
    return $before === null ? null : count_by($sums, $to) - $before;
}
