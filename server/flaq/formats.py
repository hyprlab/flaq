"""Dates, numbers and sizes in the language each page is shown in
(i18n.language()), from Babel's CLDR data: "Nov 3" or "3. Nov.", "1,234"
or "1.234", "12.4 MB" or "12,4 Mo"."""

from datetime import datetime

from babel import dates, numbers, units

from .i18n import language

MB, GB = 1024**2, 1024**3


def number(n):
    """A count, grouped the language's way. Anything else passes as it is."""
    if isinstance(n, bool) or not isinstance(n, (int, float)):
        return n
    return numbers.format_decimal(n, locale=language())


def short_date(dt: datetime, year: bool = False) -> str:
    """ "Nov 3", or "Nov 3, 2025" with the year."""
    return dates.format_skeleton("yMMMd" if year else "MMMd", dt, locale=language())


def file_size(n: int) -> str:
    """Bytes as a person reads them: 0 MB, 12.4 MB, 3.1 GB."""
    if n >= GB:
        return units.format_unit(n / GB, "digital-gigabyte", "short", format="#,##0.0", locale=language())
    return units.format_unit(
        round(n / MB, 1), "digital-megabyte", "short", format="#,##0.#", locale=language()
    )
