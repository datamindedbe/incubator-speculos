import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import App from './App';
import FlowApp from './flow/FlowApp';
import '@fontsource-variable/inter';
import './styles.css';
import './tokens.css';

// The flow UI is the default; the full classic UI stays at /?ui=classic.
const classic = new URLSearchParams(location.search).get('ui') === 'classic';

createRoot(document.getElementById('root')!).render(<StrictMode>{classic ? <App /> : <FlowApp />}</StrictMode>);
