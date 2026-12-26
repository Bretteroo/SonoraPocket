<?php
// SPDX-License-Identifier: AGPL-3.0-only

// What the collector answers: reports at /v1/report, the same without
// counting them at /v1/try, and the totals page for everything else.

declare(strict_types=1);

require __DIR__ . '/collector.php';
require __DIR__ . '/report.php';
require __DIR__ . '/countries.php';
require __DIR__ . '/downloads.php';
require __DIR__ . '/totals.php';
require __DIR__ . '/page.php';

function answer(int $now): void
{
    header('X-Content-Type-Options: nosniff');
    header('Referrer-Policy: no-referrer');
    $path = (string) parse_url($_SERVER['REQUEST_URI'] ?? '/', PHP_URL_PATH);
    if ($path === '/v1/report' || $path === '/v1/try') {
        answer_report($now, $path === '/v1/try');
        return;
    }
    try {
        $settings = settings();
        keep_errors($settings['data']);
        answer_page($settings, trim($path, '/'), $now);
    } catch (Throwable $error) {
        error_log(in_words($error));
        say(503, 'The collector has a problem of its own. If you look after it, run bin/set-up.php, and see data/errors.log.');
    }
}

function answer_report(int $now, bool $try): void
{
    try {
        $settings = settings();
        keep_errors($settings['data']);
        if (($_SERVER['REQUEST_METHOD'] ?? '') !== 'POST') {
            header('Allow: POST');
            throw new Refused('a report is sent with POST', 405);
        }
        // A web page can have its visitors' browsers post a form anywhere,
        // but not JSON.
        if (preg_match('~^application/json\s*(;|$)~i', $_SERVER['CONTENT_TYPE'] ?? '') !== 1) {
            throw new Refused('a report is application/json', 415);
        }
        $text = (string) file_get_contents('php://input', length: LARGEST + 1);
        if (strlen($text) > LARGEST) {
            throw new Refused('a report is no more than ' . LARGEST . ' bytes', 413);
        }
        [$app, $counts] = read_report($text, apps(), day_at($now));
        // The address the connection came from. A header could say anything.
        $country = country_of($_SERVER['REMOTE_ADDR'] ?? '', $settings['data'], $now);
        $totals = new Totals($settings['data']);
        $totals->add($app, week_at($now), [[REPORTS, ''], [COUNTRY, $country], ...$counts], apps()[$app]['fields'], keep: !$try);
        answer_json(200, $try ? ['counted' => false, 'accepted' => true, 'country' => $country] : ['counted' => true, 'week' => week_at($now)]);
    } catch (Refused $refused) {
        if ($refused->app !== null && !$try) {
            note_refused($settings['data'], $refused, $now);
        }
        answer_json($refused->status, ['counted' => false, 'why' => $refused->getMessage()]);
    } catch (Throwable $error) {
        error_log(in_words($error));
        answer_json(503, ['counted' => false, 'why' => 'the collector has a problem of its own']);
    }
}

/** Count a refused report by the field at fault: an app may have gone ahead of its definition here. */
function note_refused(string $folder, Refused $refused, int $now): void
{
    try {
        (new Totals($folder))->add($refused->app, week_at($now), [[REFUSED, $refused->field]]);
    } catch (Throwable $error) {
        error_log(in_words($error));
    }
}

function answer_json(int $status, array $answer): void
{
    http_response_code($status);
    header('Content-Type: application/json');
    header('Cache-Control: no-store');
    echo json_encode($answer, JSON_UNESCAPED_SLASHES | JSON_UNESCAPED_UNICODE), "\n";
}

function answer_page(array $settings, string $path, int $now): void
{
    $apps = apps();
    $app = $path === '' ? array_key_first($apps) : $path;
    if (!isset($apps[$app])) {
        say(404, 'There is nothing here.');
        return;
    }
    // The public page hides the values few players share. The whole of it
    // always needs the password.
    $public = $settings['public'] === true && !isset($_GET['full']);
    if (!$public) {
        if (!over_https()) {
            say(403, 'The password must not be sent over a connection others can read. Use https.');
            return;
        }
        if (!password_given($settings['password'])) {
            header('WWW-Authenticate: Basic realm="Usage statistics", charset="UTF-8"');
            say(401, 'The totals need a password. Any user name will do.');
            return;
        }
        header('X-Robots-Tag: noindex');
    }
    $nonce = base64_encode(random_bytes(16));
    header("Content-Security-Policy: default-src 'none'; style-src 'nonce-$nonce'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'");
    header('Content-Type: text/html; charset=utf-8');
    header($public ? 'Cache-Control: public, max-age=300' : 'Cache-Control: no-store');
    $week = is_string($_GET['week'] ?? null) && is_week($_GET['week']) ? $_GET['week'] : null;
    $by = ($_GET['by'] ?? null) === 'month' ? 'month' : (($_GET['by'] ?? null) === 'week' ? 'week' : null);
    echo (new Page(new Totals($settings['data']), $apps, $app, $public, $settings['public'] === true, $now, $week, $by))->html($nonce);
}

function over_https(): bool
{
    // PHP's own server, for trying things out, has no https.
    return PHP_SAPI === 'cli-server' || !in_array($_SERVER['HTTPS'] ?? '', ['', 'off'], true) || ($_SERVER['HTTP_X_FORWARDED_PROTO'] ?? '') === 'https';
}

function password_given(string $hash): bool
{
    $given = $_SERVER['PHP_AUTH_PW'] ?? null;
    // Some set-ups pass on only the header itself.
    if ($given === null && preg_match('/^Basic\s+(\S+)$/i', $_SERVER['HTTP_AUTHORIZATION'] ?? $_SERVER['REDIRECT_HTTP_AUTHORIZATION'] ?? '', $part) === 1) {
        $given = explode(':', (string) base64_decode($part[1]), 2)[1] ?? null;
    }
    return $given !== null && $hash !== '' && password_verify($given, $hash);
}

function say(int $status, string $words): void
{
    http_response_code($status);
    header('Content-Type: text/plain; charset=utf-8');
    header('Cache-Control: no-store');
    echo $words, "\n";
}
