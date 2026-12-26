<?php
// SPDX-License-Identifier: AGPL-3.0-only

// What Sonora Pocket reports. The README's "Adding an app" says what the
// parts of this mean. Upload a change here before the release that needs it:
// a report with a value that is not listed is refused.

return [
    'name' => 'Sonora Pocket',
    // The day of the first release. Nothing was installed before it.
    'since' => '2026-12-18',
    'fields' => [
        'model' => [
            'title' => 'Model',
            'one of' => [
                'y2' => 'Innioasis Y2',
            ],
        ],
        // A build sent to a player by a developer has a + in its number.
        'version' => [
            'title' => 'Sonora Pocket version',
            'like' => '\d{1,3}\.\d{1,3}\.\d{1,3}(-[a-z0-9.]{1,16})?',
            'most' => 40,
        ],
        'system' => [
            'title' => 'System',
            'like' => '[A-Za-z0-9][A-Za-z0-9 ._+-]{0,47}',
            'most' => 40,
            'left out' => 'Not known to the player',
        ],
        'style' => [
            'title' => 'Style',
            'like' => '[a-z0-9]+(-[a-z0-9]+){0,7}',
            'most' => 300,
            // The styles whose names are not their ids with capitals.
            'names' => [
                'above-the-clouds' => 'Above the Clouds',
                'heads-up' => 'Heads-Up',
                'ink-in-water' => 'Ink in Water',
                'lava' => 'Lava Lamp',
                'newtons-method' => "Newton's Method",
                'rain-on-glass' => 'Rain on Glass',
                'rings-of-saturn' => 'Rings of Saturn',
                'sea-of-clouds' => 'Sea of Clouds',
                'snake-scales' => 'Dragon Skin',
            ],
        ],
        'style_changed' => ['title' => 'Style ever changed', 'yes or no' => true],
        'language' => [
            'title' => 'Language',
            'one of' => [
                'en-US' => 'English (US)',
                'cs-CZ' => 'Czech',
                'da-DK' => 'Danish',
                'de-DE' => 'German',
                'es-ES' => 'Spanish',
                'fi-FI' => 'Finnish',
                'fr-FR' => 'French',
                'hu-HU' => 'Hungarian',
                'it-IT' => 'Italian',
                'ja-JP' => 'Japanese',
                'ko-KR' => 'Korean',
                'nb-NO' => 'Norwegian',
                'nl-NL' => 'Dutch',
                'pl-PL' => 'Polish',
                'pt-BR' => 'Portuguese (Brazil)',
                'pt-PT' => 'Portuguese (Portugal)',
                'sv-SE' => 'Swedish',
                'uk-UA' => 'Ukrainian',
                'zh-CN' => 'Chinese (Simplified)',
                'zh-TW' => 'Chinese (Traditional)',
            ],
        ],
        'sonos' => [
            'title' => 'Sonos system',
            'one of' => ['S1' => 'S1', 'S2' => 'S2', 'both' => 'S1 and S2'],
            'left out' => 'None found',
        ],
        'installed' => ['title' => 'Installed', 'day' => true],
        'last_report' => ['title' => 'Reported last', 'week' => true, 'or' => ['none' => 'Never before']],
        'days_used' => ['title' => 'Days used in the last week', 'number' => [0, 7]],
        'used' => [
            'title' => 'Used in the last week',
            'any of' => [
                'this-device' => 'Music on the player itself',
                'fm-radio' => 'FM radio',
                'bluetooth' => 'Bluetooth',
                'doom' => 'Doom',
                'scenes' => 'Scenes',
                'alarms' => 'Alarms',
                'sleep-timer' => 'Sleep timer',
                'lyrics' => 'Lyrics',
                'search' => 'Search',
                'grouping' => 'Grouping rooms',
            ],
        ],
        // What an hour with the screen on and no cable in takes.
        'battery' => [
            'title' => 'Battery per hour, screen on',
            'number' => [0, 100],
            'unit' => '%',
            'ranges' => [0, 5, 10, 15, 20, 30],
            'or' => ['unknown' => 'Not measured yet'],
        ],
        // A player with more than 99 says 99.
        'app_crashes' => ['title' => 'App crashes in the last week', 'number' => [0, 99], 'ranges' => [0, 1, 2, 5, 20]],
        'backend_crashes' => ['title' => 'Background service crashes in the last week', 'number' => [0, 99], 'ranges' => [0, 1, 2, 5, 20]],
        'update_failed' => ['title' => 'An update failed', 'yes or no' => true],
        'update_undone' => ['title' => 'An update was undone', 'yes or no' => true],
    ],
    // Whose downloads GitHub counts, and which of a release's files are
    // which, in small letters or capitals. A pattern names the model.
    'github' => [
        'repository' => 'Bretteroo/SonoraPocket',
        'update' => 'sonora-pocket-(?<model>[a-z0-9]+)-update-[0-9][^/]*\.zip',
        'install' => 'sonora-pocket-(?<model>[a-z0-9]+)-[0-9][^/]*\.zip',
    ],
];
