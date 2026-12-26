<?php
// SPDX-License-Identifier: AGPL-3.0-only

// What every part of the collector needs: where things are, the settings, the
// apps it takes reports from, its log, and the calendar.

declare(strict_types=1);

define('HOME', dirname(__DIR__));
const SETTINGS = HOME . '/settings.php';

/** Something is not as it should be, in words for whoever looks after the collector. */
final class Trouble extends RuntimeException {}

/** The settings, with a default for each one that can be left out. */
function settings(): array
{
    if (!is_file(SETTINGS)) {
        throw new Trouble('there is no settings.php yet; run bin/set-up.php');
    }
    $settings = (static fn () => require SETTINGS)();
    if (!is_array($settings)) {
        throw new Trouble('settings.php does not return an array');
    }
    return $settings + ['password' => '', 'public' => false, 'github_token' => '', 'data' => HOME . '/data'];
}

/** Each app that reports, by its id: one file in apps/ for each. */
function apps(): array
{
    static $apps = null;
    if ($apps === null) {
        $apps = [];
        foreach (glob(HOME . '/apps/*.php') ?: [] as $file) {
            $apps[basename($file, '.php')] = (static fn () => require $file)();
        }
    }
    return $apps;
}

/**
 * Errors go to a file of the collector's own and never into an answer. PHP
 * puts no address in it, and nothing here may either.
 */
function keep_errors(string $folder): void
{
    error_reporting(E_ALL);
    ini_set('display_errors', '0');
    ini_set('log_errors', '1');
    ini_set('error_log', "$folder/errors.log");
    // The arguments of a call in a trace could hold an address.
    ini_set('zend.exception_ignore_args', '1');
    stop_at_errors();
}

/** A warning ends what is being done, like any other error. */
function stop_at_errors(): void
{
    set_error_handler(static function (int $level, string $message, string $file, int $line): bool {
        // What a newer PHP only advises against still works.
        if (($level & (E_DEPRECATED | E_USER_DEPRECATED)) !== 0) {
            error_log(sprintf('%s (%s:%d)', $message, basename($file), $line));
            return true;
        }
        throw new ErrorException($message, 0, $level, $file, $line);
    });
}

/** Delete those of these files that are there. */
function remove(string ...$files): void
{
    array_map(unlink(...), array_filter($files, is_file(...)));
}

/** An error in one line for the log. */
function in_words(Throwable $error): string
{
    return $error instanceof Trouble ? $error->getMessage() : sprintf('%s: %s (%s:%d)', $error::class, $error->getMessage(), basename($error->getFile()), $error->getLine());
}

// Days are written 2026-12-31 and weeks 2026-W53, as ISO 8601 numbers them:
// from Monday to Sunday, in UTC. Both sort as text.

function day_at(int $time): string
{
    return gmdate('Y-m-d', $time);
}

function week_at(int $time): string
{
    return gmdate('o-\WW', $time);
}

/** Midnight at the start of a day. */
function start_of_day(string $day): int
{
    return (new DateTimeImmutable("$day 00:00:00", new DateTimeZone('UTC')))->getTimestamp();
}

/** Midnight at the start of a week's Monday. */
function start_of_week(string $week): int
{
    [$year, $number] = sscanf($week, '%4d-W%2d');
    return (new DateTimeImmutable('now', new DateTimeZone('UTC')))->setISODate($year, $number)->setTime(0, 0)->getTimestamp();
}

/** The week so many weeks after this one, or before it. */
function week_after(string $week, int $weeks = 1): string
{
    return week_at(start_of_week($week) + $weeks * 7 * 86400);
}

/** Whether a text is a day there is, 2026-12-31. */
function is_day(string $text): bool
{
    return preg_match('/^(\d{4})-(\d\d)-(\d\d)$/D', $text, $part) === 1 && checkdate((int) $part[2], (int) $part[3], (int) $part[1]);
}

/** Whether a text is a week there is, 2026-W53. */
function is_week(string $text): bool
{
    return preg_match('/^\d{4}-W\d\d$/D', $text) === 1 && week_after($text, 0) === $text;
}
