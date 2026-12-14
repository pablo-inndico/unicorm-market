# Startup completion fixture correction

The first three-clock fixture used a four-second-old source. The actual unchanged
Settings source freshness limit is three seconds; the terminal-label age budget
is a separate five-second cadence. The fixture therefore returned before capture.
Its two original failing logs are retained; they are NOT causal evidence that a
missing completion-time guard was detected. The corrected case uses a fresh
two-second reference and explicitly asserts that all three capture clock reads
were consumed. No production age, Settings, protocol or outcome changed.
