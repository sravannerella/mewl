# Mewl samples

| Example | What it shows |
| --- | --- |
| [HTTP health check](sample.mewl) | A listener and a reusable DataWeave subflow. |
| [RAML APIKit health check](apikit/sample.mewl) | A listener, APIKit router, and convention-named `get:\health:sample-api` flow. |

Copy the matching sample’s `.mewl` file and its adjacent `resources/` directory into a new directory. Run `mewl install`, `mewl validate`, and `mewl generate` from that directory.
