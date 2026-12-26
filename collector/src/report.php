<?php
// SPDX-License-Identifier: AGPL-3.0-only

// Taking a report apart. Whatever a caller sends is refused unless every
// part of it is something the app's definition (apps/) allows.

declare(strict_types=1);

/** The most a report may be, in bytes. */
const LARGEST = 2048;

/** Stand for a value past a field's limit, and a field the report left out. No value looks like them. */
const OTHER = '*';
const LEFT_OUT = '-';

/** A report that is not counted. The reason is told to the caller, and never repeats what they sent. */
final class Refused extends RuntimeException
{
    public function __construct(string $why, public readonly int $status = 422, public readonly ?string $app = null, public readonly string $field = '')
    {
        parent::__construct($why);
    }
}

/**
 * What a report adds one to: the app's id, and pairs of a field and a value.
 *
 * @return array{string, list<array{string, string}>}
 */
function read_report(string $text, array $apps, string $today): array
{
    // No deeper than a list in an object.
    $report = json_decode($text, true, 3);
    if (!is_array($report) || array_is_list($report)) {
        throw new Refused('a report is one JSON object', 400);
    }
    $id = $report['app'] ?? null;
    if (!is_string($id) || !isset($apps[$id])) {
        throw new Refused('"app" is not the id of an app that is counted here');
    }
    unset($report['app']);
    $fields = $apps[$id]['fields'];
    if (array_diff_key($report, $fields) !== []) {
        throw new Refused('there is a field that this app does not have', app: $id);
    }
    $counts = [];
    foreach ($fields as $name => $field) {
        if (array_key_exists($name, $report)) {
            $values = values($field, $report[$name], $apps[$id]['since'], $today) ?? throw new Refused("\"$name\" has a value it cannot have", app: $id, field: $name);
        } elseif (isset($field['left out'])) {
            $values = [LEFT_OUT];
        } else {
            throw new Refused("\"$name\" is missing", app: $id, field: $name);
        }
        foreach ($values as $value) {
            $counts[] = [$name, $value];
        }
    }
    return [$id, $counts];
}

/** The values to count for a field, or null if it cannot have this one. */
function values(array $field, mixed $value, string $since, string $today): ?array
{
    if (isset($field['yes or no'])) {
        return is_bool($value) ? [$value ? 'yes' : 'no'] : null;
    }
    if (isset($field['any of'])) {
        $known = is_array($value) && array_is_list($value) && array_all_strings($value) && array_diff($value, array_keys($field['any of'])) === [];
        return $known && count(array_unique($value)) === count($value) ? $value : null;
    }
    if (isset($field['number']) && is_int($value)) {
        [$least, $most] = $field['number'];
        return $least <= $value && $value <= $most ? [(string) $value] : null;
    }
    $allowed = is_string($value) && match (true) {
        isset($field['or'][$value]) => true,
        isset($field['one of']) => isset($field['one of'][$value]),
        isset($field['like']) => preg_match("~^(?:{$field['like']})$~D", $value) === 1,
        isset($field['day']) => $value === 'unknown' || (is_day($value) && $since <= $value && $value <= $today),
        isset($field['week']) => is_week($value) && week_at(start_of_day($since)) <= $value && $value < week_at(start_of_day($today)),
        default => false,
    };
    return $allowed ? [$value] : null;
}

function array_all_strings(array $values): bool
{
    return array_filter($values, is_string(...)) === $values;
}
