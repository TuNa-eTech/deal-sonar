import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import "./styles/app.css";
import "./styles/components.css";
import "./styles/work-screens.css";
import "./styles/management.css";
import "./styles/triage.css";
import "./styles/radar-wizard.css";
import "./styles/dealsora.css";
import "./styles/screens/inbox.css";
import "./styles/screens/table-posts.css";
import "./styles/screens/radar.css";
import "./styles/screens/groups-health.css";
import "./styles/screens/settings.css";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
