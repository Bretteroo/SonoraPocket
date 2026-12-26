<?php
// SPDX-License-Identifier: AGPL-3.0-only

// Fetching over https, for the daily job.

declare(strict_types=1);

/**
 * What a URL gives, or null if there is nothing there (404). With `$to`, the
 * contents go into that file, and what comes back is empty. It tries three
 * times.
 */
function fetch(string $url, array $headers = [], ?string $to = null, int $pause = 60): ?string
{
    for ($left = 2; ; $left--) {
        $file = $to === null ? null : fopen($to, 'wb');
        $curl = curl_init($url);
        curl_setopt_array($curl, [
            CURLOPT_USERAGENT => 'Sonora-Statistics',
            CURLOPT_HTTPHEADER => $headers,
            CURLOPT_CONNECTTIMEOUT => 20,
            CURLOPT_TIMEOUT => 300,
            CURLOPT_FOLLOWLOCATION => true,
            CURLOPT_MAXREDIRS => 3,
            CURLOPT_REDIR_PROTOCOLS => CURLPROTO_HTTPS,
        ] + ($file === null ? [CURLOPT_RETURNTRANSFER => true] : [CURLOPT_FILE => $file]));
        $body = curl_exec($curl);
        $status = curl_getinfo($curl, CURLINFO_RESPONSE_CODE);
        $wrong = curl_error($curl);
        if ($file !== null) {
            fclose($file);
        }
        if ($status === 200 && $body !== false) {
            return is_string($body) ? $body : '';
        }
        if ($status === 404) {
            return null;
        }
        // GitHub allows each address some requests an hour without a token,
        // and the servers of a shared host have one address between them.
        $limited = in_array($status, [403, 429], true);
        if ($left === 0 || $limited) {
            $host = (string) parse_url($url, PHP_URL_HOST);
            throw new Trouble("$host answered " . ($wrong !== '' ? $wrong : "with HTTP $status") . ($limited && $host === 'api.github.com' ? '. If this goes on, put a token under github_token in settings.php (see the README).' : ''));
        }
        sleep($pause);
    }
}
