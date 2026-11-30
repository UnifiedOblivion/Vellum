import "./styles/tokens.css";
import { mount } from "svelte";
import Overlay from "./overlay/Overlay.svelte";

export default mount(Overlay, { target: document.getElementById("overlay")! });
